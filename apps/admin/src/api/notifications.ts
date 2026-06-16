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
  'comment.mentioned': '评论提及',
  'comment.replied': '新评论',
  'item.referenced': '被引用',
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
    case 'comment.mentioned':
    case 'comment.replied': {
      const projectId = n.payload.project_id as number | undefined
      const tt = n.payload.target_type as string | undefined
      const tid = n.payload.target_id as number | undefined
      if (tt === 'work_item' && tid != null) {
        return { name: 'work-item-page', params: { id: String(tid) } }
      }
      if (tt === 'document' && tid != null && projectId != null) {
        return { name: 'project-docs', params: { id: String(projectId) }, query: { doc: String(tid) } }
      }
      return null
    }
    case 'item.referenced': {
      // 跳到「被引用的目标」本身——点开即见自己条目下的反链面板，闭环
      const projectId = n.payload.project_id as number | undefined
      const tt = n.payload.target_type as string | undefined
      const tid = n.payload.target_id as number | undefined
      if (tid == null) return null
      switch (tt) {
        case 'work_item':
          return { name: 'work-item-page', params: { id: String(tid) } }
        case 'document':
          return projectId != null
            ? { name: 'project-docs', params: { id: String(projectId) }, query: { doc: String(tid) } }
            : null
        case 'drawing':
          return projectId != null
            ? { name: 'project-drawing-detail', params: { id: String(projectId), drwId: String(tid) } }
            : null
        case 'design':
          return projectId != null
            ? { name: 'project-design-detail', params: { id: String(projectId), dsnId: String(tid) } }
            : null
        default:
          return null
      }
    }
    default:
      return null
  }
}
