import client from './client'

export type RequirementStatus = 'draft' | 'reviewing' | 'approved' | 'rejected' | 'archived'
export type Priority = 'p0' | 'p1' | 'p2' | 'p3'

export interface Requirement {
  id: number
  project_id: number
  key: string
  title: string
  content: string | null
  status: RequirementStatus
  priority: Priority
  author_id: number
  extras: Record<string, unknown>
  created_at: string
  updated_at: string
}

export interface RequirementReview {
  id: number
  actor_id: number
  action: 'submit' | 'approve' | 'reject' | 'archive' | 'reopen'
  reason: string | null
  created_at: string
}

export interface LinkedStory {
  work_item_id: number
  key: string
  title: string
  status: string
  assignee_id: number | null
  linked_by: number
  linked_at: string
}

export interface LinkedRequirement {
  requirement_id: number
  key: string
  title: string
  status: RequirementStatus
}

export interface CreateRequirementPayload {
  title: string
  content?: string
  priority?: Priority
  extras?: Record<string, unknown>
}

export interface UpdateRequirementPayload {
  title?: string
  content?: string
  priority?: Priority
  extras?: Record<string, unknown>
}

export interface ListRequirementsQuery {
  status?: RequirementStatus
  q?: string
  priority?: Priority
}

// ============ CRUD ============

export async function listRequirements(
  projectId: number,
  query: ListRequirementsQuery = {},
) {
  const { data } = await client.get<Requirement[]>(
    `/projects/${projectId}/requirements`,
    { params: query },
  )
  return data
}

export async function getRequirement(reqId: number) {
  const { data } = await client.get<Requirement>(`/requirements/${reqId}`)
  return data
}

export async function createRequirement(
  projectId: number,
  payload: CreateRequirementPayload,
) {
  const { data } = await client.post<Requirement>(
    `/projects/${projectId}/requirements`,
    payload,
  )
  return data
}

export async function updateRequirement(
  reqId: number,
  payload: UpdateRequirementPayload,
) {
  const { data } = await client.patch<Requirement>(`/requirements/${reqId}`, payload)
  return data
}

export async function deleteRequirement(reqId: number) {
  await client.delete(`/requirements/${reqId}`)
}

// ============ 状态机 ============

async function actOnRequirement(reqId: number, verb: string, reason?: string) {
  const { data } = await client.post<Requirement>(`/requirements/${reqId}/${verb}`, { reason })
  return data
}

export function submitRequirement(reqId: number, reason?: string) {
  return actOnRequirement(reqId, 'submit', reason)
}

export function approveRequirement(reqId: number, reason?: string) {
  return actOnRequirement(reqId, 'approve', reason)
}

export function rejectRequirement(reqId: number, reason?: string) {
  return actOnRequirement(reqId, 'reject', reason)
}

export function archiveRequirement(reqId: number, reason?: string) {
  return actOnRequirement(reqId, 'archive', reason)
}

export function reopenRequirement(reqId: number, reason?: string) {
  return actOnRequirement(reqId, 'reopen', reason)
}

// ============ 评审记录 ============

export async function listReviews(reqId: number) {
  const { data } = await client.get<RequirementReview[]>(`/requirements/${reqId}/reviews`)
  return data
}

// ============ 关联 Story ============

export async function listLinks(reqId: number) {
  const { data } = await client.get<LinkedStory[]>(`/requirements/${reqId}/links`)
  return data
}

export async function addLink(reqId: number, workItemId: number) {
  await client.post(`/requirements/${reqId}/links`, { work_item_id: workItemId })
}

export async function removeLink(reqId: number, workItemId: number) {
  await client.delete(`/requirements/${reqId}/links/${workItemId}`)
}

/** 反查：某 Story 关联到了哪些需求 */
export async function listWorkItemRequirements(wiId: number) {
  const { data } = await client.get<LinkedRequirement[]>(`/work-items/${wiId}/requirements`)
  return data
}

// ============ 视觉辅助 ============

export const REQUIREMENT_STATUS_META: Record<
  RequirementStatus,
  { label: string; color: string }
> = {
  draft: { label: '草稿', color: 'bg-zinc-200 text-zinc-700' },
  reviewing: { label: '评审中', color: 'bg-amber-200 text-amber-800' },
  approved: { label: '已批准', color: 'bg-emerald-200 text-emerald-800' },
  rejected: { label: '已驳回', color: 'bg-rose-200 text-rose-800' },
  archived: { label: '已归档', color: 'bg-slate-300 text-slate-700' },
}

export const REQUIREMENT_STATUS_ORDER: RequirementStatus[] = [
  'draft',
  'reviewing',
  'approved',
  'rejected',
  'archived',
]

export const REQUIREMENT_PRIORITY_META: Record<Priority, { label: string; color: string }> = {
  p0: { label: 'P0', color: '#f56c6c' },
  p1: { label: 'P1', color: '#e6a23c' },
  p2: { label: 'P2', color: '#409eff' },
  p3: { label: 'P3', color: '#909399' },
}
