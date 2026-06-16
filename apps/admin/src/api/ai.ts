import { fetchEventSource } from '@microsoft/fetch-event-source'
import { useAuthStore } from '@/stores/auth'

/**
 * 流正常结束的内部信号。
 * fetchEventSource 在服务端关流后默认**自动重连**（按断线重连设计），
 * 对我们的一次性 AI 流意味着：同一请求被反复重发、LLM 反复计费、前端行重复堆积。
 * onclose 抛出本错误终止库的重连循环；调用侧把它当正常结束静默吞掉。
 */
class StreamClosed extends Error {
  constructor() {
    super('stream closed')
  }
}

export interface DraftResult {
  type: string
  title: string
  description?: string
  priority?: string
  acceptance_criteria?: string
  story_point?: number | string
  extras?: { severity?: string; reproduce_steps?: string }
}

export interface DraftHandlers {
  onDelta: (text: string) => void
  onResult: (draft: DraftResult) => void
  onError: (message: string) => void
}

/** 发起工作项起草，SSE 回流 delta(摘要)/result(结构化)/error。 */
export async function streamWorkItemDraft(
  payload: { input: string; project_id: number; type?: string },
  handlers: DraftHandlers,
  signal?: AbortSignal,
): Promise<void> {
  const auth = useAuthStore()
  try {
    await fetchEventSource('/api/ai/work-item-draft', {
      method: 'POST',
      headers: {
        'content-type': 'application/json',
        authorization: `Bearer ${auth.token}`,
      },
      body: JSON.stringify(payload),
      signal,
      openWhenHidden: true,
      async onopen(res) {
        // SSE 不走 axios 拦截器，401 在此自行跳登录
        if (res.status === 401) {
          location.replace('/auth/login')
          throw new Error('登录已过期，请重新登录')
        }
        if (!res.ok) throw new Error(`请求失败 (HTTP ${res.status})`)
      },
      onmessage(msg) {
        if (msg.event === 'delta') handlers.onDelta(msg.data)
        else if (msg.event === 'result') {
          try {
            handlers.onResult(JSON.parse(msg.data) as DraftResult)
          } catch {
            handlers.onError('解析结果失败')
          }
        } else if (msg.event === 'error') handlers.onError(msg.data)
      },
      onclose() {
        throw new StreamClosed() // 一次性流：服务端关流即结束，禁止默认自动重连
      },
      onerror(err) {
        if (!(err instanceof StreamClosed)) {
          handlers.onError(err instanceof Error ? err.message : '连接中断，请重试')
        }
        throw err // 阻止 fetchEventSource 自动重试
      },
    })
  } catch (e) {
    if (!(e instanceof StreamClosed)) throw e // 正常关流静默返回
  }
}

export interface SubTaskDraft {
  type: string
  title: string
  description?: string
  priority?: string
  story_point?: number | string
  /** 仅 bug：{ severity } 等，批量创建时透传 */
  extras?: Record<string, unknown>
}

export interface BreakdownHandlers {
  onItem: (item: SubTaskDraft) => void
  onDone: (count: number) => void
  onError: (message: string) => void
}

/** 发起 Story 拆解，SSE 回流 item(逐条子任务)/done(总数)/error。 */
export async function streamBreakdown(
  payload: { story_id: number; hint?: string },
  handlers: BreakdownHandlers,
  signal?: AbortSignal,
): Promise<void> {
  const auth = useAuthStore()
  try {
    await fetchEventSource('/api/ai/work-item-breakdown', {
      method: 'POST',
      headers: {
        'content-type': 'application/json',
        authorization: `Bearer ${auth.token}`,
      },
      body: JSON.stringify(payload),
      signal,
      openWhenHidden: true,
      async onopen(res) {
        // SSE 不走 axios 拦截器，401 在此自行跳登录
        if (res.status === 401) {
          location.replace('/auth/login')
          throw new Error('登录已过期，请重新登录')
        }
        if (!res.ok) throw new Error(`请求失败 (HTTP ${res.status})`)
      },
      onmessage(msg) {
        if (msg.event === 'item') {
          try {
            handlers.onItem(JSON.parse(msg.data) as SubTaskDraft)
          } catch {
            /* 坏行跳过，后端已兜底 */
          }
        } else if (msg.event === 'done') {
          handlers.onDone(Number(msg.data) || 0)
        } else if (msg.event === 'error') {
          handlers.onError(msg.data)
        }
      },
      onclose() {
        throw new StreamClosed() // 一次性流：服务端关流即结束，禁止默认自动重连
      },
      onerror(err) {
        if (!(err instanceof StreamClosed)) {
          handlers.onError(err instanceof Error ? err.message : '连接中断，请重试')
        }
        throw err // 阻止 fetchEventSource 自动重试
      },
    })
  } catch (e) {
    if (!(e instanceof StreamClosed)) throw e // 正常关流静默返回
  }
}

export interface PrSummaryHandlers {
  onDelta: (text: string) => void
  onDone: () => void
  onError: (message: string) => void
}

/** 发起 PR AI 摘要，SSE 回流 delta(摘要片段)/done/error。 */
export async function streamPrSummary(
  prId: number,
  handlers: PrSummaryHandlers,
  signal?: AbortSignal,
): Promise<void> {
  const auth = useAuthStore()
  try {
    await fetchEventSource(`/api/pulls/${prId}/ai-summary`, {
      method: 'POST',
      headers: { authorization: `Bearer ${auth.token}` },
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
        if (msg.event === 'delta') handlers.onDelta(msg.data)
        else if (msg.event === 'done') handlers.onDone()
        else if (msg.event === 'error') handlers.onError(msg.data)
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
