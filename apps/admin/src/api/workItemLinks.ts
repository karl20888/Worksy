import client from './client'

export type LinkKind =
  | 'blocks'
  | 'blocked_by'
  | 'relates_to'
  | 'parent_of'
  | 'child_of'
  | 'duplicates'
  | 'duplicated_by'

/** 后端能接受的"发起方向" kind（4 种） */
export type LinkKindOutgoing = 'blocks' | 'relates_to' | 'parent_of' | 'duplicates'

export interface LinkPeer {
  id: number
  key: string
  title: string
  type: 'requirement' | 'task' | 'bug'
  status: 'backlog' | 'doing' | 'reviewing' | 'done'
  priority: 'p0' | 'p1' | 'p2' | 'p3'
}

export interface WorkItemLink {
  id: number
  kind: LinkKind
  peer: LinkPeer
  created_by: number
  created_at: string
}

export interface LinksResponse {
  outgoing: WorkItemLink[]
  incoming: WorkItemLink[]
}

export async function listLinks(workItemId: number) {
  const { data } = await client.get<LinksResponse>(`/work-items/${workItemId}/links`)
  return data
}

export async function addLink(workItemId: number, toId: number, kind: LinkKindOutgoing) {
  const { data } = await client.post<WorkItemLink>(`/work-items/${workItemId}/links`, {
    to_id: toId,
    kind,
  })
  return data
}

export async function deleteLink(linkId: number) {
  await client.delete(`/work-item-links/${linkId}`)
}

/** 4 种可创建的 kind 在前端的 UI 元数据 */
export const OUTGOING_KIND_META: Record<
  LinkKindOutgoing,
  { label: string; emoji: string; color: string }
> = {
  blocks:      { label: '阻塞',   emoji: '⛔', color: '#ef4444' },
  relates_to:  { label: '相关',   emoji: '🔗', color: '#4f7df3' },
  parent_of:   { label: '父任务', emoji: '🌳', color: '#10b981' },
  duplicates:  { label: '重复于', emoji: '♻️', color: '#909399' },
}

/** 7 种 kind（含反向）的中文标签 */
export const KIND_LABEL: Record<LinkKind, string> = {
  blocks:         '⛔ 阻塞了',
  blocked_by:     '⛔ 被阻塞于',
  relates_to:     '🔗 关联',
  parent_of:      '🌳 父任务',
  child_of:       '🌱 子任务',
  duplicates:     '♻️ 重复于',
  duplicated_by:  '♻️ 被重复于',
}
