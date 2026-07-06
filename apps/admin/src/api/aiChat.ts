import { fetchEventSource } from '@microsoft/fetch-event-source'
import { useAuthStore } from '@/stores/auth'
import client from './client'

// ——————————————————————————————————
// 类型
// ——————————————————————————————————

export interface ConversationView {
  id: number
  title: string
  agent_type: string
  user_id: number
  created_at: string
  updated_at: string
}

export interface MessageView {
  id: number
  conversation_id: number
  role: string
  content: string
  metadata?: {
    model?: string
    provider?: string
    image_url?: string
    size?: string
    video_id?: string
    status?: string
    video_url?: string
    seconds?: string
  } | null
  created_at: string
}

export interface ConversationDetail {
  conversation: ConversationView
  messages: MessageView[]
}

export interface ImageGenResult {
  image_url?: string
}

export interface VideoCreateResult {
  video_id: string
  status: string
}

export interface VideoPollResult {
  status: string
  progress?: number
  video_url?: string
  size?: string
  seconds?: string
  error?: string
}

// ——————————————————————————————————
// SSE 流式聊天
// ——————————————————————————————————

class StreamClosed extends Error {
  constructor() {
    super('stream closed')
  }
}

export interface ChatHandlers {
  onMeta: (info: {
    user_message: MessageView
    model: string
    provider: string
    title?: string | null
  }) => void
  onChunk: (text: string) => void
  onFinal: (info: {
    message: MessageView
    model: string
    provider: string
  }) => void
  onImage?: (info: {
    message: MessageView
    image_url: string
  }) => void
  onError: (message: string) => void
  onTitleChanged?: (title: string) => void
}

/** SSE 流式文本聊天，可选 imageUrl 触发多模态视觉理解 */
export async function streamChat(
  convId: number,
  content: string,
  handlers: ChatHandlers,
  signal?: AbortSignal,
  imageUrl?: string,
): Promise<void> {
  const auth = useAuthStore()
  try {
    await fetchEventSource(`/api/ai-chat/conversations/${convId}/stream`, {
      method: 'POST',
      headers: {
        'content-type': 'application/json',
        authorization: `Bearer ${auth.token}`,
      },
      body: JSON.stringify({ content, image_url: imageUrl ?? null }),
      signal,
      openWhenHidden: true,
      async onopen(res) {
        if (res.status === 401) {
          location.replace('/auth/login')
          throw new Error('登录已过期，请重新登录')
        }
        if (!res.ok) throw new Error(`请求失败 (HTTP ${res.status})`)
      },
      onmessage(msg) {
        if (msg.event === 'meta') {
          try {
            const info = JSON.parse(msg.data)
            handlers.onMeta(info)
            if (info.title && handlers.onTitleChanged) {
              handlers.onTitleChanged(info.title)
            }
          } catch { /* ignore */ }
        } else if (msg.event === 'chunk') {
          handlers.onChunk(msg.data)
        } else if (msg.event === 'final') {
          try {
            handlers.onFinal(JSON.parse(msg.data))
          } catch { /* ignore */ }
        } else if (msg.event === 'image') {
          try {
            const info = JSON.parse(msg.data)
            if (handlers.onImage) handlers.onImage(info)
          } catch { /* ignore */ }
        } else if (msg.event === 'error') {
          handlers.onError(msg.data)
        }
      },
      onclose() {
        throw new StreamClosed()
      },
      onerror(err) {
        if (!(err instanceof StreamClosed)) {
          handlers.onError(err instanceof Error ? err.message : '连接中断，请重试')
        }
        throw err
      },
    })
  } catch (e) {
    if (!(e instanceof StreamClosed)) throw e
  }
}

// ——————————————————————————————————
// 对话 CRUD（axios）
// ——————————————————————————————————

export async function listConversations(agentType?: string): Promise<ConversationView[]> {
  const params = agentType ? { agent_type: agentType } : {}
  const { data } = await client.get('/ai-chat/conversations', { params })
  return data
}

export async function createConversation(agentType: string, title?: string): Promise<ConversationView> {
  const { data } = await client.post('/ai-chat/conversations', { agent_type: agentType, title })
  return data
}

export async function getConversation(id: number): Promise<ConversationDetail> {
  const { data } = await client.get(`/ai-chat/conversations/${id}`)
  return data
}

export async function updateConversation(id: number, title: string): Promise<ConversationView> {
  const { data } = await client.patch(`/ai-chat/conversations/${id}`, { title })
  return data
}

export async function deleteConversation(id: number): Promise<void> {
  await client.delete(`/ai-chat/conversations/${id}`)
}

// ——————————————————————————————————
// 图片生成
// ——————————————————————————————————

export async function generateImage(
  convId: number,
  prompt: string,
  size?: string,
  extraBody?: Record<string, unknown>,
): Promise<ImageGenResult> {
  const { data } = await client.post(`/ai-chat/conversations/${convId}/image`, {
    prompt,
    size: size || '1024x768',
    extra_body: extraBody,
  }, { timeout: 120000 }) // 图片生成需 15-60s
  return data
}

// ——————————————————————————————————
// 视频生成 + 轮询
// ——————————————————————————————————

export interface VideoParams {
  height?: number
  width?: number
  num_frames?: number
  frame_rate?: number
  image?: string
  negative_prompt?: string
  extra_body?: Record<string, unknown>
}

export async function createVideoTask(
  convId: number,
  prompt: string,
  params?: VideoParams,
): Promise<VideoCreateResult> {
  const { data } = await client.post(`/ai-chat/conversations/${convId}/video`, {
    prompt,
    ...params,
  }, { timeout: 60000 })
  return data
}

export async function pollVideoStatus(
  videoId: string,
  conversationId?: number,
): Promise<VideoPollResult> {
  const params = conversationId ? { conversation_id: conversationId } : {}
  // completed 态后端要下载视频落盘（10-20s），默认 15s 超时会误杀，调到 60s
  const { data } = await client.get(`/ai-chat/videos/${videoId}/status`, {
    params,
    timeout: 60000,
  })
  return data
}
