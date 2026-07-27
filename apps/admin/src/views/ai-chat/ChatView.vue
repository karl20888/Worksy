<script setup lang="ts">
import { ref, computed, nextTick, watch, onMounted, onBeforeUnmount } from 'vue'
import { Send, Square, Paperclip, X, AtSign } from 'lucide-vue-next'
import { PopoverRoot, PopoverAnchor, PopoverPortal, PopoverContent } from 'reka-ui'
import { UiSelect, toast, type SelectOption } from '@/ui'
import MessageBubble from './MessageBubble.vue'
import RefChips from './RefChips.vue'
import { toChip, fallbackChip, type ChatRefChip } from './refChip'
import { useMentionSuggest } from '@/composables/useMentionSuggest'
import ReferencePicker from '@/components/rich/ReferencePicker.vue'
import { resolveRefs, type MentionItem, type RefType } from '@/api/references'
import {
  streamChat,
  generateImage as apiGenerateImage,
  createVideoTask,
  pollVideoStatus,
  type MessageView,
  type MessageStatus,
  type ChatHandlers,
} from '@/api/aiChat'
import client from '@/api/client'

const props = defineProps<{
  conversationId: number
  agentType: string
  aiAvatarUrl: string | null
  messages: MessageView[]
  streaming: boolean
  /** 会话绑定的项目；null = 全局通用会话，没有业务上下文可引用 */
  projectId: number | null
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
watch(() => props.conversationId, () => {
  stopVideoPolling()
  localMsgs.value = [...props.messages]
  refChips.value = [] // 引用是"这条消息"的上下文，换会话不该跟着串台
  closeRefPicker()
  resumePendingVideos()
  void ensureRefLabels()
})
function syncToParent() { emit('update:messages', [...localMsgs.value]) }

/** 按 id 局部改一条消息（整表替换保证引用变更、触发渲染） */
function patchMsg(id: number, patch: Partial<MessageView>) {
  localMsgs.value = localMsgs.value.map((m) => (m.id === id ? { ...m, ...patch } : m))
}

/** axios(CanceledError) 与 fetch(AbortError) 的取消信号形态不同，统一识别 */
function isAbortError(e: unknown): boolean {
  const err = e as { code?: string; name?: string } | null
  return err?.code === 'ERR_CANCELED' || err?.name === 'CanceledError' || err?.name === 'AbortError'
}

// ———————————————————————————
// 输入状态
// ———————————————————————————
const inputText = ref('')
const inputLoading = ref(false)
const abortCtrl = ref<AbortController | null>(null)
const scrollContainer = ref<HTMLElement | null>(null)
/**
 * 当前"在途"的那条占位气泡（三种模式共用一个出口）。
 * 记 id 是为了让迟到的 finally 不会把**新**请求的加载态误清掉。
 */
const pending = ref<{ id: number; kind: AgentMode } | null>(null)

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
// 业务引用：把项目里的需求/文档等 @ 给 AI
// ———————————————————————————
/** 只放行内容实体：人塞不进上下文；代码文件还要带 ref/path，本轮不支持 */
const REF_TYPES: RefType[] = ['work_item', 'document', 'drawing', 'design']
const MAX_REFS = 10

const suggest = useMentionSuggest(REF_TYPES)
const refChips = ref<ChatRefChip[]>([])
const showRefPicker = ref(false)
/** 输入框里敲 @ 触发时记下这段文字的位置——选中后要抹掉它：引用走 refs 参数，不该留在正文里 */
const refAnchor = ref<{ start: number; end: number } | null>(null)
const textareaEl = ref<HTMLTextAreaElement | null>(null)

/** 引用只对文本聊天有意义：生图/生视频接口没有 refs 通道，摆出入口只会误导 */
const canRef = computed(() => props.projectId != null && mode.value === 'chat')

// 切走聊天模式后残留的弹层会飘在参数区上面，直接收掉
watch(mode, () => { if (!canRef.value) closeRefPicker() })

/**
 * 按钮入口=替用户敲一个 @。
 * 让两条触发路径共用同一套锚点逻辑：既能接着打字筛选，弹层也永远跟着输入框的失焦一起收，
 * 不会出现"没焦点可失、点哪儿都关不掉"的孤儿弹层。
 */
function openRefPicker() {
  if (!canRef.value) return
  const el = textareaEl.value
  const v = inputText.value
  // 没焦点时 selectionStart 恒为 0，照它插会把 @ 塞到已输入内容的最前面
  const focused = el != null && document.activeElement === el
  const pos = focused ? (el.selectionStart ?? v.length) : v.length
  // 紧贴单词后面的 @ 会被当成邮箱而不触发，补个空格
  const insert = /[A-Za-z0-9_]/.test(v[pos - 1] ?? '') ? ' @' : '@'
  inputText.value = v.slice(0, pos) + insert + v.slice(pos)
  const at = pos + insert.length - 1
  refAnchor.value = { start: at, end: at + 1 }
  showRefPicker.value = true
  void suggest.query(props.projectId!, '')
  nextTick(() => { el?.focus(); el?.setSelectionRange(at + 1, at + 1) })
}

function closeRefPicker() {
  showRefPicker.value = false
  refAnchor.value = null
  suggest.reset()
}

/** 光标左边找 @：找到就把它后面那截当关键词搜（与评论区的触发规则保持一致） */
function checkRefTrigger(el: HTMLTextAreaElement) {
  if (!canRef.value) return
  const value = el.value
  const cursor = el.selectionStart ?? value.length
  let i = cursor - 1
  while (i >= 0) {
    const c = value[i]
    if (c === '@') {
      const prev = i === 0 ? '' : value[i - 1]
      // 紧跟在字母数字后面的 @ 多半是邮箱，不该弹
      if (prev !== '' && /[A-Za-z0-9_]/.test(prev)) break
      const tail = value.slice(i + 1, cursor)
      if (!/^[A-Za-z0-9_一-龥:.\-/]*$/.test(tail)) break
      refAnchor.value = { start: i, end: cursor }
      showRefPicker.value = true
      suggest.run(props.projectId!, tail)
      return
    }
    if (/\s/.test(c)) break
    i--
  }
  closeRefPicker()
}

/** 敲出来的 "@关键词" 只是触发器，选完就得抹掉——留在正文里等于给 AI 塞噪音 */
function stripRefTrigger() {
  const anchor = refAnchor.value
  if (!anchor) return
  const v = inputText.value
  inputText.value = v.slice(0, anchor.start) + v.slice(anchor.end)
  const el = textareaEl.value
  nextTick(() => { el?.focus(); el?.setSelectionRange(anchor.start, anchor.start) })
}

function addRef(item: MentionItem) {
  const chip = toChip(item)
  if (!chip) return
  // 重复 / 超限也要收掉触发词，否则 "@" 会孤零零留在输入框里跟着消息发出去
  if (refChips.value.some((c) => c.token === chip.token)) {
    stripRefTrigger()
    closeRefPicker()
    return
  }
  if (refChips.value.length >= MAX_REFS) {
    toast.error(`一次最多引用 ${MAX_REFS} 项`)
    stripRefTrigger()
    closeRefPicker()
    return
  }
  refChips.value = [...refChips.value, chip]
  refLabels.value = { ...refLabels.value, [chip.token]: chip }
  stripRefTrigger()
  closeRefPicker()
}

function removeRef(token: string) {
  refChips.value = refChips.value.filter((c) => c.token !== token)
}

/** token → 展示标签。发送时直接写入；历史消息里的靠 resolve 批量补 */
const refLabels = ref<Record<string, ChatRefChip>>({})
const resolveTried = new Set<string>()

async function ensureRefLabels() {
  const want = new Set<string>()
  for (const m of localMsgs.value) {
    for (const t of m.metadata?.refs ?? []) {
      if (!refLabels.value[t] && !resolveTried.has(t)) want.add(t)
    }
  }
  if (want.size === 0) return
  // 先记账再请求：解析不出来的（实体已删）不该每次进会话都再打一轮接口
  for (const t of want) resolveTried.add(t)
  try {
    const map = await resolveRefs([...want])
    const next = { ...refLabels.value }
    for (const [token, r] of Object.entries(map)) {
      const chip = fallbackChip(token)
      if (!chip || !r.exists) continue
      next[token] = { ...chip, label: r.label ?? r.title ?? chip.label }
    }
    refLabels.value = next
  } catch { /* 解析失败留给 fallbackChip 兜底显示 */ }
}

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
  const refs = refChips.value.map((c) => c.token)
  inputText.value = ''
  inputLoading.value = true
  emit('streaming', true)
  closeRefPicker()

  const ctrl = new AbortController()
  abortCtrl.value = ctrl

  const userMeta: NonNullable<MessageView['metadata']> = {}
  if (imageUrl) userMeta.image_url = imageUrl
  if (refs.length > 0) userMeta.refs = refs
  localMsgs.value = [...localMsgs.value, {
    id: Date.now(), conversation_id: props.conversationId, role: 'user',
    content: text, metadata: Object.keys(userMeta).length > 0 ? userMeta : null,
    created_at: new Date().toISOString(),
  }]
  clearUploadedImage()
  refChips.value = []
  scrollToBottom()

  let assistantText = ''
  const tempId = -Date.now()
  // 已经收口过（final / error）就别再被后续的 catch 覆盖成泛化文案，否则具体错因会丢
  let settled = false
  pending.value = { id: tempId, kind: 'chat' }
  localMsgs.value = [...localMsgs.value, {
    id: tempId, conversation_id: props.conversationId, role: 'assistant',
    content: '', metadata: null, created_at: new Date().toISOString(), status: 'streaming',
  }]
  scrollToBottom()

  const handlers: ChatHandlers = {
    onMeta() {},
    onChunk(d) {
      assistantText += d
      patchMsg(tempId, { content: assistantText })
      scrollToBottom()
    },
    onFinal(info) {
      settled = true
      localMsgs.value = localMsgs.value.map((m) => m.id === tempId ? { ...info.message, status: 'done' as MessageStatus } : m)
      syncToParent()
      finishIfPending(tempId)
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
      if (settled) return
      settled = true
      markError(tempId, `❌ ${msg}`)
    },
  }

  try { await streamChat(props.conversationId, text, handlers, ctrl.signal, imageUrl || undefined, refs) }
  catch {
    // 走到这儿说明流是异常断的：必须写错误文案，否则占位气泡停在空内容 + streaming 态 = 永久假"生成中"
    if (!ctrl.signal.aborted && !settled) { settled = true; markError(tempId, '⚠️ 生成失败，请重试') }
  }
  finally {
    // 流"正常关闭"却没送来 final 时（网关截断 SSE、后端 final 发送落空），
    // 上面两条路都不会执行 —— 不在这里兜底，气泡就永远停在 streaming、输入框永久锁死。
    if (!ctrl.signal.aborted && !settled) {
      settled = true
      if (assistantText) patchMsg(tempId, { status: 'done' }) // 已生成的半截内容留着
      else markError(tempId, '⚠️ 连接中断，请重试')
      finishIfPending(tempId)
    }
  }
}

/** 出错的唯一出口：SSE onError 与 catch 都走它，杜绝"有的路径写文案有的不写"的分叉 */
function markError(msgId: number, text: string) {
  patchMsg(msgId, { content: text, status: 'error' })
  syncToParent()
  finishIfPending(msgId)
}

function finishChat() { emit('streaming', false); inputLoading.value = false; abortCtrl.value = null; pending.value = null }
/** 只有收尾的确实是当前在途请求时才解锁输入，避免旧请求的迟到回调打断新请求 */
function finishIfPending(msgId: number) { if (pending.value?.id === msgId) finishChat() }

/** 停止：三种模式统一收口——掐断请求 + 停轮询 + 把在途气泡落到终态，不留会一直闪的孤儿 */
function stopStream() {
  abortCtrl.value?.abort()
  abortCtrl.value = null
  const cur = pending.value
  // 模式感知：只掐当前这一次生成；顺手把后台恢复的其它视频轮询也打死就冤枉了
  if (cur?.kind === 'video') stopVideoTask(cur.id)
  else if (!cur) stopVideoPolling()
  localMsgs.value = localMsgs.value.map((m) => {
    if (m.status !== 'streaming') return m
    // 图片/视频占位没有增量文本，直接换掉；聊天已吐出的半截答案要保留
    const isMedia = !!m.metadata?.video_id || (cur != null && cur.id === m.id && cur.kind !== 'chat')
    return {
      ...m,
      content: isMedia || !m.content ? '⏹ 已停止' : `${m.content}\n\n⏹ 已停止`,
      // 视频气泡还挂着 queued/in_progress 会继续转圈，改成 stopped 让转圈消失
      metadata: m.metadata?.video_id ? { ...m.metadata, status: 'stopped' } : m.metadata,
      status: 'error' as MessageStatus,
    }
  })
  syncToParent()
  finishChat()
}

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

  const ctrl = new AbortController()
  abortCtrl.value = ctrl

  const placeholderId = -Date.now()
  pending.value = { id: placeholderId, kind: 'image' }
  localMsgs.value = [...localMsgs.value, {
    id: placeholderId, conversation_id: props.conversationId, role: 'assistant',
    content: `🎨 正在生成图片（${effectiveSize.value}）...`, metadata: null,
    created_at: new Date().toISOString(), status: 'streaming',
  }]
  scrollToBottom()

  try {
    const extra: Record<string, unknown> | undefined = refImageUrl.value
      ? { image: [refImageUrl.value], response_format: 'url' }
      : undefined
    const result = await apiGenerateImage(props.conversationId, prompt, effectiveSize.value, extra, ctrl.signal)
    patchMsg(placeholderId, {
      content: `已生成图片：${prompt}`,
      metadata: { image_url: result.image_url, size: effectiveSize.value },
      status: 'done',
    })
    refImageUrl.value = ''
    scrollToBottom()
  } catch (e: unknown) {
    // 用户主动停止：气泡已由 stopStream 落成"已停止"，别再盖一层报错吓人
    if (!isAbortError(e)) {
      patchMsg(placeholderId, { content: `❌ ${e instanceof Error ? e.message : '生成失败'}`, status: 'error' })
    }
  } finally {
    syncToParent()
    finishIfPending(placeholderId)
  }
}

// ———————————————————————————
// 视频生成：单链轮询
//  之前是双轨（A 120s 起 / B 60s 起）：请求量翻倍、两条链抢着改同一条消息，
//  而用户要等满 60s 才见到第一个反馈。改成一条链——3s 首查、之后每 8s 一次。
// ———————————————————————————
const VIDEO_FIRST_DELAY_MS = 3_000
const VIDEO_INTERVAL_MS = 8_000
/** 超过它就别耗着用户了，落错误态给个准话 */
const VIDEO_MAX_WAIT_MS = 8 * 60 * 1000
/** 偶发抖动容忍，连续这么多次失败才判定真出事 */
const VIDEO_MAX_FAIL_STREAK = 3

interface VideoTask {
  videoId: string
  msgId: number
  startedAt: number
  progress: number | null
  timer: ReturnType<typeof setTimeout> | null
  failStreak: number
  ctrl: AbortController
}
/** 支持多条并存：刷新恢复时历史里可能不止一条卡在"生成中" */
const videoTasks = new Map<number, VideoTask>()
let videoTicker: ReturnType<typeof setInterval> | null = null

function formatWait(sec: number): string {
  if (sec < 60) return `${sec}s`
  return `${Math.floor(sec / 60)}m ${sec % 60}s`
}

/** 唯一的"生成中"文案写入者：每秒刷新，让用户看得见时间在走 */
function ensureVideoTicker() {
  if (videoTicker) return
  videoTicker = setInterval(() => {
    if (videoTasks.size === 0) { stopVideoTicker(); return }
    const now = Date.now()
    for (const task of videoTasks.values()) {
      const sec = Math.max(0, Math.floor((now - task.startedAt) / 1000))
      const pct = task.progress != null && task.progress > 0 ? `（${task.progress}%）` : ''
      patchMsg(task.msgId, { content: `🎬 生成中… 已等待 ${formatWait(sec)}${pct}` })
    }
  }, 1000)
}

function stopVideoTicker() {
  if (videoTicker) { clearInterval(videoTicker); videoTicker = null }
}

async function sendVideo() {
  const prompt = inputText.value.trim()
  if (!prompt || inputLoading.value) return
  const [w, h] = effectiveVideoSize.value.split('x').map(Number)
  const frames = effectiveNumFrames.value
  const fps = parseInt(videoFrameRate.value) || 24
  inputText.value = ''
  inputLoading.value = true
  emit('streaming', true)

  const ctrl = new AbortController()
  abortCtrl.value = ctrl
  // 创建请求还在途时停止按钮就已经可点，这时还拿不到 video_id。
  // 不先占位，stopStream 会因 pending 为空而把后台恢复的其它视频轮询一并打死。
  pending.value = { id: -1, kind: 'video' }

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
    }, ctrl.signal)
    const vid = Date.now()
    pending.value = { id: vid, kind: 'video' }
    localMsgs.value = [...localMsgs.value, {
      id: vid, conversation_id: props.conversationId, role: 'assistant',
      content: '🎬 生成中… 已等待 0s',
      metadata: { video_id: result.video_id, status: 'queued' },
      created_at: new Date().toISOString(), status: 'streaming',
    }]
    videoRefUrl.value = ''
    scrollToBottom()
    startVideoPolling(result.video_id, vid)
  } catch (e: unknown) {
    if (!isAbortError(e)) toast.error(e instanceof Error ? e.message : '视频创建失败')
    finishChat()
  }
}

/** 单次状态查询；返回 true 表示这条任务已收口，无需再排下一轮 */
async function checkVideoOnce(task: VideoTask): Promise<boolean> {
  try {
    const s = await pollVideoStatus(task.videoId, props.conversationId, task.ctrl.signal)
    if (!videoTasks.has(task.msgId)) return true // 等待期间被停掉了，别再写回
    task.failStreak = 0
    if (s.status === 'completed') {
      patchMsg(task.msgId, {
        content: '视频已生成完成',
        metadata: { video_id: task.videoId, status: 'completed', video_url: s.video_url, seconds: s.seconds },
        status: 'done',
      })
      settleVideo(task)
      return true
    }
    // 后端未配置模型 / 网络失败 / 上游轮询出错都返回 HTTP 200 + status:'error'，
    // 只认 failed 会把这些当成"还在生成"，一路假装转圈到 8 分钟超时。
    // 未知状态同样按终态处理，宁可报错也不让用户干等。
    const PENDING = ['queued', 'in_progress', 'running', 'processing']
    if (!PENDING.includes(s.status)) {
      failVideo(task, `❌ 视频生成失败：${s.error ?? s.status ?? '未知'}`)
      return true
    }
    task.progress = s.progress ?? null
    patchMsg(task.msgId, { metadata: { video_id: task.videoId, status: s.status } })
    return false
  } catch (e) {
    if (isAbortError(e)) return true // 主动停止：静默退出，气泡由 stopStream 收口
    task.failStreak += 1
    // 全盘静默会让"查不动了"看起来跟"还在生成"一模一样，连续失败必须说话
    if (task.failStreak >= VIDEO_MAX_FAIL_STREAK) {
      toast.error('视频状态查询连续失败，已停止轮询')
      failVideo(task, '❌ 视频状态查询失败，请稍后重试')
      return true
    }
    return false
  }
}

async function pollTick(task: VideoTask) {
  if (!videoTasks.has(task.msgId)) return
  const done = await checkVideoOnce(task)
  if (done || !videoTasks.has(task.msgId)) return
  if (Date.now() - task.startedAt > VIDEO_MAX_WAIT_MS) {
    failVideo(task, '⏱ 视频生成超时，请稍后重试')
    return
  }
  task.timer = setTimeout(() => { void pollTick(task) }, VIDEO_INTERVAL_MS)
}

function startVideoPolling(videoId: string, msgId: number, startedAt = Date.now()) {
  stopVideoTask(msgId) // 同一条消息只挂一条链，防止重发/恢复叠成双份请求
  const task: VideoTask = {
    videoId, msgId, startedAt, progress: null, timer: null, failStreak: 0, ctrl: new AbortController(),
  }
  videoTasks.set(msgId, task)
  task.timer = setTimeout(() => { void pollTick(task) }, VIDEO_FIRST_DELAY_MS)
  ensureVideoTicker()
}

function settleVideo(task: VideoTask) {
  stopVideoTask(task.msgId)
  syncToParent()
  finishIfPending(task.msgId)
  scrollToBottom()
}

function failVideo(task: VideoTask, text: string) {
  patchMsg(task.msgId, {
    content: text,
    metadata: { video_id: task.videoId, status: 'failed' },
    status: 'error',
  })
  settleVideo(task)
}

function stopVideoTask(msgId: number) {
  const task = videoTasks.get(msgId)
  if (!task) return
  if (task.timer) clearTimeout(task.timer)
  task.ctrl.abort()
  videoTasks.delete(msgId)
  if (videoTasks.size === 0) stopVideoTicker()
}

function stopVideoPolling() {
  for (const task of videoTasks.values()) {
    if (task.timer) clearTimeout(task.timer)
    task.ctrl.abort()
  }
  videoTasks.clear()
  stopVideoTicker()
}

/**
 * 刷新页面后 setTimeout 链随组件一起没了，历史里 queued/in_progress 的视频会永远停在转圈。
 * 挂载/换会话时重新接上，起算点用消息创建时间，超时上限才算得准。
 */
function resumePendingVideos() {
  for (const m of localMsgs.value) {
    const st = m.metadata?.status
    const videoId = m.metadata?.video_id
    if (!videoId || (st !== 'queued' && st !== 'in_progress')) continue
    if (videoTasks.has(m.id)) continue
    const parsed = new Date(m.created_at).getTime()
    const startedAt = Number.isFinite(parsed) ? parsed : Date.now()
    // 后端只在 completed 时回写 metadata，失败/放弃的视频在库里永远是 queued。
    // 不卡陈旧度的话，每次进会话都会给这些僵尸任务各起一条轮询、各发一次真实请求。
    if (Date.now() - startedAt > VIDEO_MAX_WAIT_MS) {
      patchMsg(m.id, {
        content: '⏱ 视频生成超时，请稍后重试',
        metadata: { ...m.metadata, status: 'failed' },
        status: 'error',
      })
      continue
    }
    startVideoPolling(videoId, m.id, startedAt)
  }
}

onMounted(() => { resumePendingVideos(); void ensureRefLabels() })
onBeforeUnmount(() => { stopVideoPolling(); abortCtrl.value?.abort() })

// ———————————————————————————
// 提交
// ———————————————————————————
function onSubmit() {
  if (mode.value === 'image') sendImage()
  else if (mode.value === 'video') sendVideo()
  else sendChat()
}
function onKeydown(e: KeyboardEvent) {
  // 引用弹层开着时方向键/回车归它用，否则一敲回车消息就发出去了、选不中候选
  if (showRefPicker.value) {
    if (e.key === 'ArrowDown') { e.preventDefault(); suggest.move(1); return }
    if (e.key === 'ArrowUp') { e.preventDefault(); suggest.move(-1); return }
    if (e.key === 'Escape') { e.preventDefault(); closeRefPicker(); return }
    if ((e.key === 'Enter' || e.key === 'Tab') && suggest.active.value) {
      e.preventDefault()
      addRef(suggest.active.value)
      return
    }
  }
  if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); onSubmit() }
}

function onInputEvent(e: Event) {
  const t = e.target as HTMLTextAreaElement
  nextTick(() => checkRefTrigger(t))
}

/** 延迟关闭：候选项是 mousedown 选中的，立刻关会让点击落空 */
function onInputBlur() { setTimeout(closeRefPicker, 150) }
</script>

<template>
  <div class="flex-1 flex flex-col min-h-0">
    <div ref="scrollContainer" class="flex-1 overflow-y-auto px-4 py-4">
      <div class="max-w-[760px] mx-auto flex flex-col gap-4">
        <MessageBubble v-for="msg in localMsgs" :key="msg.id" :message="msg" :ai-avatar-url="aiAvatarUrl" :ref-labels="refLabels" />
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

        <!-- 已选引用（与下方"已上传图片预览"同一块区域、同一套删除交互） -->
        <div v-if="canRef && refChips.length > 0" class="mb-2">
          <RefChips :chips="refChips" removable @remove="removeRef" />
        </div>

        <!-- 已上传聊天图片预览 -->
        <div v-if="uploadedImageUrl" class="mb-2 inline-flex items-start gap-2 relative">
          <img :src="uploadedImageUrl" class="max-h-20 rounded-lg border border-border" />
          <button class="absolute -top-1 -right-1 size-5 rounded-full bg-destructive text-destructive-foreground flex items-center justify-center cursor-pointer" @click="clearUploadedImage"><X class="size-3" /></button>
        </div>

        <!-- 输入行 -->
        <PopoverRoot :open="showRefPicker" @update:open="(v: boolean) => !v && closeRefPicker()">
          <PopoverAnchor as-child>
            <div class="flex items-end gap-2">
              <template v-if="mode === 'chat'">
                <input ref="fileInput" type="file" accept="image/*" class="hidden" @change="handleUpload" />
                <button class="p-2 rounded-lg border border-border hover:bg-accent shrink-0 cursor-pointer" :disabled="inputLoading || uploadLoading" title="上传图片" @click="fileInput?.click()">
                  <span v-if="uploadLoading" class="inline-block size-4 border-2 border-current border-t-transparent rounded-full animate-spin" />
                  <Paperclip v-else class="size-4" />
                </button>
              </template>
              <button v-if="canRef"
                class="p-2 rounded-lg border border-border hover:bg-accent shrink-0 cursor-pointer"
                :class="showRefPicker ? 'border-[var(--color-primary)] text-[var(--color-primary)]' : ''"
                :disabled="inputLoading"
                title="引用项目里的需求/任务/Bug/文档/画板/设计（也可直接在输入框敲 @）"
                @mousedown.prevent="showRefPicker ? closeRefPicker() : openRefPicker()"
              ><AtSign class="size-4" /></button>
              <textarea v-model="inputText"
                ref="textareaEl"
                :placeholder="mode === 'chat' ? (canRef ? '输入消息，@ 引用项目内容，Enter 发送...' : '输入消息，Enter 发送...') : mode === 'image' ? '描述你想要的画面...' : '描述你想要的视频...'"
                rows="1"
                class="flex-1 resize-none rounded-lg border border-border bg-background px-3 py-2 text-sm focus:outline-none focus:ring-2 focus:ring-primary/30 min-h-[40px] max-h-[120px]"
                :disabled="inputLoading"
                @keydown="onKeydown"
                @input="onInputEvent"
                @click="(e) => checkRefTrigger(e.target as HTMLTextAreaElement)"
                @blur="onInputBlur"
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
          </PopoverAnchor>
          <PopoverPortal>
            <PopoverContent
              side="top"
              align="start"
              :side-offset="6"
              class="z-[100]"
              @open-auto-focus.prevent
              @close-auto-focus.prevent
              @interact-outside.prevent
            >
              <ReferencePicker
                :groups="suggest.groups.value"
                :active-uid="suggest.activeUid.value"
                :loading="suggest.loading.value"
                @pick="addRef"
                @hover="suggest.hover"
              />
            </PopoverContent>
          </PopoverPortal>
        </PopoverRoot>
      </div>
    </div>
  </div>
</template>
