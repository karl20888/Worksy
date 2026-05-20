import client from './client'

export type NotificationKind =
  | 'work_item.assigned'
  | 'work_item.status_changed'
  | 'member.invited'
  | 'document.updated'
  | string

export interface NotificationView {
  id: number
  kind: NotificationKind
  title: string
  body: string | null
  payload: Record<string, unknown>
  read_at: string | null
  created_at: string
}

export interface UnreadCount {
  unread: number
}

export async function listNotifications(unreadOnly = false, limit = 50) {
  const { data } = await client.get<NotificationView[]>('/notifications', {
    params: { unread_only: unreadOnly, limit },
  })
  return data
}

export async function unreadCount() {
  const { data } = await client.get<UnreadCount>('/notifications/unread-count')
  return data.unread
}

export async function markRead(opts: { ids?: number[]; all?: boolean }) {
  await client.post('/notifications/read', opts)
}

export const KIND_LABELS: Record<string, string> = {
  'work_item.assigned': '工作项指派',
  'work_item.status_changed': '状态变更',
  'member.invited': '项目邀请',
  'document.updated': '文档更新',
}

export function kindLabel(kind: string): string {
  return KIND_LABELS[kind] ?? kind
}

/**
 * 根据通知类型与 payload 计算应该跳转的路由。
 * 返回 null 表示该类型不可跳转。
 */
export function routeForNotification(n: NotificationView): null | {
  name: string
  params?: Record<string, string>
  query?: Record<string, string>
} {
  switch (n.kind) {
    case 'work_item.assigned':
    case 'work_item.status_changed': {
      const projectId = n.payload.project_id as number | undefined
      const workItemId = n.payload.work_item_id as number | undefined
      if (projectId == null) return null
      return {
        name: 'project-list',
        params: { id: String(projectId) },
        query: workItemId ? { open: String(workItemId) } : undefined,
      }
    }
    case 'member.invited': {
      const projectId = n.payload.project_id as number | undefined
      if (projectId == null) return null
      return { name: 'project-overview', params: { id: String(projectId) } }
    }
    case 'document.updated': {
      const projectId = n.payload.project_id as number | undefined
      if (projectId == null) return null
      return { name: 'project-docs', params: { id: String(projectId) } }
    }
    default:
      return null
  }
}
