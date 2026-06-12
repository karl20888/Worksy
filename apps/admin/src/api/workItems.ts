import client from './client'

export type WorkItemType = 'story' | 'task' | 'bug'
export type WorkItemStatus = 'backlog' | 'doing' | 'reviewing' | 'done'
export type WorkItemPriority = 'p0' | 'p1' | 'p2' | 'p3'

/** DoD 检查清单项 */
export interface DodChecklistItem {
  id: string
  text: string
  checked: boolean
  checked_by: number | null
  checked_at: string | null
}

/** 故事点斐波那契取值 */
export const STORY_POINTS = [1, 2, 3, 5, 8, 13, 21] as const

export interface WorkItem {
  id: number
  project_id: number
  iteration_id: number | null
  parent_id: number | null
  key: string
  type: WorkItemType
  title: string
  description: string | null
  status: WorkItemStatus
  priority: WorkItemPriority
  assignee_id: number | null
  reporter_id: number
  estimate_hours: number | null
  story_point: number | null
  acceptance_criteria: string | null
  dod_checklist: DodChecklistItem[] | null
  start_date: string | null
  due_date: string | null
  extras: Record<string, unknown>
  bug_status: BugStatus | null
  review_status: ReviewStatus | null
  origin_test_case_id: number | null
  created_at: string
  updated_at: string
}

export interface CreateWorkItemPayload {
  type: WorkItemType
  title: string
  description?: string
  priority?: WorkItemPriority
  assignee_id?: number | null
  iteration_id?: number | null
  parent_id?: number | null
  estimate_hours?: number
  story_point?: number
  acceptance_criteria?: string
  start_date?: string
  due_date?: string
  extras?: Record<string, unknown>
  origin_test_case_id?: number | null
}

export interface UpdateWorkItemPayload {
  title?: string
  description?: string
  status?: WorkItemStatus
  priority?: WorkItemPriority
  assignee_id?: number | null
  iteration_id?: number | null
  parent_id?: number | null
  estimate_hours?: number | null
  story_point?: number | null
  acceptance_criteria?: string | null
  dod_checklist?: DodChecklistItem[]
  start_date?: string | null
  due_date?: string | null
  extras?: Record<string, unknown>
  origin_test_case_id?: number | null
}

export interface ListWorkItemsQuery {
  type?: WorkItemType
  status?: WorkItemStatus
  iteration_id?: number
  assignee?: string // "me" | "unassigned" | numeric id
  q?: string
  parent_id?: number // 0 = 只查顶层
  root_only?: boolean
}

export async function listWorkItems(projectId: number, query: ListWorkItemsQuery = {}) {
  const { data } = await client.get<WorkItem[]>(`/projects/${projectId}/work-items`, {
    params: query,
  })
  return data
}

export async function createWorkItem(projectId: number, payload: CreateWorkItemPayload) {
  const { data } = await client.post<WorkItem>(`/projects/${projectId}/work-items`, payload)
  return data
}

export async function getWorkItem(id: number) {
  const { data } = await client.get<WorkItem>(`/work-items/${id}`)
  return data
}

export async function updateWorkItem(id: number, payload: UpdateWorkItemPayload) {
  const { data } = await client.patch<WorkItem>(`/work-items/${id}`, payload)
  return data
}

export async function deleteWorkItem(id: number) {
  await client.delete(`/work-items/${id}`)
}

// ============ 视觉辅助 ============

export const STATUS_META: Record<
  WorkItemStatus,
  { label: string; color: string; bg: string }
> = {
  backlog: { label: '待办', color: '#909399', bg: '#f4f4f5' },
  doing: { label: '进行中', color: '#409eff', bg: '#ecf5ff' },
  reviewing: { label: '待评审', color: '#e6a23c', bg: '#fdf6ec' },
  done: { label: '已完成', color: '#67c23a', bg: '#f0f9eb' },
}

export const TYPE_META: Record<WorkItemType, { label: string; color: string; icon: string }> = {
  story: { label: '需求', color: '#67c23a', icon: 'Document' },
  task: { label: '任务', color: '#409eff', icon: 'Memo' },
  bug: { label: 'Bug', color: '#f56c6c', icon: 'WarnTriangleFilled' },
}

/** 哪些类型可挂到哪些父类型下（前端校验，与后端 is_valid_parent_type 对齐） */
export const ALLOWED_PARENT_TYPES: Record<WorkItemType, WorkItemType[]> = {
  story: [], // story 不再挂父（直接归属 iteration）
  task: ['story'],
  bug: ['story'],
}

export const PRIORITY_META: Record<WorkItemPriority, { label: string; color: string }> = {
  p0: { label: 'P0', color: '#f56c6c' },
  p1: { label: 'P1', color: '#e6a23c' },
  p2: { label: 'P2', color: '#409eff' },
  p3: { label: 'P3', color: '#909399' },
}

export const STATUS_ORDER: WorkItemStatus[] = ['backlog', 'doing', 'reviewing', 'done']

// ============ Story 评审状态机（iter/4） ============

export type ReviewStatus = 'pending' | 'approved'

export const REVIEW_STATUS_META: Record<ReviewStatus, { label: string; color: string }> = {
  pending:  { label: '待审核', color: 'bg-amber-200 text-amber-800' },
  approved: { label: '已审核', color: 'bg-emerald-200 text-emerald-800' },
}

export async function submitReview(wiId: number): Promise<{ review_status: ReviewStatus }> {
  const { data } = await client.post<{ review_status: ReviewStatus }>(`/work-items/${wiId}/review/submit`)
  return data
}

export async function approveReview(wiId: number): Promise<{ review_status: ReviewStatus }> {
  const { data } = await client.post<{ review_status: ReviewStatus }>(`/work-items/${wiId}/review/approve`)
  return data
}

// ============ Bug 专属状态机（iter/2） ============

export type BugStatus = 'open' | 'in_progress' | 'fixed' | 'verified' | 'closed'
export type BugAction = 'assign' | 'fix' | 'verify' | 'close' | 'reopen'

export const BUG_STATUS_META: Record<BugStatus, { label: string; color: string }> = {
  open: { label: '待处理', color: 'bg-rose-200 text-rose-800' },
  in_progress: { label: '处理中', color: 'bg-amber-200 text-amber-800' },
  fixed: { label: '已修复', color: 'bg-sky-200 text-sky-800' },
  verified: { label: '已验证', color: 'bg-emerald-200 text-emerald-800' },
  closed: { label: '已关闭', color: 'bg-zinc-300 text-zinc-700' },
}

export interface BugExtras {
  id: number
  key: string
  title: string
  bug_status: BugStatus | null
  extras: Record<string, unknown>
}

export async function bugTransition(
  wiId: number,
  payload: { action: BugAction; reason?: string },
): Promise<{ bug_status: BugStatus; key: string }> {
  const { data } = await client.post(`/work-items/${wiId}/bug/transition`, payload)
  return data
}

export async function getBugExtras(wiId: number): Promise<BugExtras> {
  const { data } = await client.get<BugExtras>(`/work-items/${wiId}/bug-extras`)
  return data
}

export interface BatchItemInput {
  type: 'task' | 'bug'
  title: string
  description?: string | null
  priority?: string | null
  story_point?: number | null
  /** 仅 bug：{ severity } 等，原样落 extras */
  extras?: Record<string, unknown> | null
}

/** AI 拆解结果批量挂到父 Story 下，返回创建的子项列表 */
export async function batchCreateWorkItems(
  parentId: number,
  items: BatchItemInput[],
): Promise<WorkItem[]> {
  const { data } = await client.post<WorkItem[]>('/work-items/batch', {
    parent_id: parentId,
    items,
  })
  return data
}
