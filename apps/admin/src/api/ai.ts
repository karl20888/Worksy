import { fetchEventSource } from '@microsoft/fetch-event-source'
import { useAuthStore } from '@/stores/auth'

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
  await fetchEventSource('/api/ai/work-item-draft', {
    method: 'POST',
    headers: {
      'content-type': 'application/json',
      authorization: `Bearer ${auth.token}`,
    },
    body: JSON.stringify(payload),
    signal,
    openWhenHidden: true,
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
    onerror(err) {
      handlers.onError(String(err))
      throw err // 阻止 fetchEventSource 自动重试
    },
  })
}
