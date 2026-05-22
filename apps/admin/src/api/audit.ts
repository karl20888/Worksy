import client from './client'

export interface AuditEntry {
  id: number
  actor_id: number
  actor_name: string
  actor_username: string
  action: string
  target_type: string
  target_id: number
  project_id: number | null
  summary: string
  before: unknown | null
  after: unknown | null
  created_at: string
}

export interface ListAuditOptions {
  project_id?: number
  actor_id?: number
  target_type?: string
  before_id?: number
  limit?: number
}

export async function listAuditLogs(opts: ListAuditOptions = {}) {
  const { data } = await client.get<AuditEntry[]>('/audit-logs', { params: opts })
  return data
}

/** action 字符串 → 显示标签 + emoji + 颜色 */
export const ACTION_META: Record<string, { label: string; emoji: string; color: string }> = {
  'project.create':           { label: '创建项目',   emoji: '🚀', color: '#4f7df3' },
  'project.update':           { label: '更新项目',   emoji: '✏️', color: '#4f7df3' },
  'project.archive':          { label: '归档项目',   emoji: '📦', color: '#909399' },
  'member.add':               { label: '加入成员',   emoji: '👋', color: '#10b981' },
  'member.role_change':       { label: '角色变更',   emoji: '🔁', color: '#f59e0b' },
  'member.remove':            { label: '移除成员',   emoji: '👋', color: '#ef4444' },
  'iteration.create':         { label: '新建迭代',   emoji: '🏁', color: '#6c5ce7' },
  'iteration.update':         { label: '更新迭代',   emoji: '✏️', color: '#6c5ce7' },
  'iteration.delete':         { label: '删除迭代',   emoji: '🗑', color: '#ef4444' },
  'work_item.create':         { label: '新建工作项', emoji: '✨', color: '#4f7df3' },
  'work_item.update':         { label: '更新工作项', emoji: '✏️', color: '#4f7df3' },
  'work_item.status_change':  { label: '状态变更',   emoji: '🔀', color: '#06b6d4' },
  'work_item.delete':         { label: '删除工作项', emoji: '🗑', color: '#ef4444' },
  'document.create':          { label: '新建文档',   emoji: '📄', color: '#10b981' },
  'document.update':          { label: '更新文档',   emoji: '✏️', color: '#10b981' },
  'document.delete':          { label: '删除文档',   emoji: '🗑', color: '#ef4444' },
  'comment.create':           { label: '发表评论',   emoji: '💬', color: '#f59e0b' },
  'attachment.upload':        { label: '上传附件',   emoji: '📎', color: '#06b6d4' },
  'attachment.delete':        { label: '删除附件',   emoji: '🗑', color: '#ef4444' },
}

export function actionMeta(action: string) {
  return ACTION_META[action] ?? { label: action, emoji: '•', color: '#909399' }
}
