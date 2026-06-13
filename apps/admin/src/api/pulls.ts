import client from './client'
import type { AxiosError } from 'axios'
import type { FileDiff, CommitItem, ResolvedUser } from './repos'

export type PrStatus = 'open' | 'merged' | 'closed'
export type ReviewState = 'approved' | 'changes_requested' | 'commented'

/** PR 状态中文（PrList/PrDetail 共用） */
export const PR_STATUS_LABEL: Record<PrStatus, string> = {
  open: '进行中',
  merged: '已合并',
  closed: '已关闭',
}
/** 审批态中文 */
export const REVIEW_STATE_LABEL: Record<string, string> = {
  approved: '已批准',
  changes_requested: '请求修改',
  commented: '已评论',
}
/** PR 状态语义色（open 绿 / merged 紫 / closed 灰） */
export function prStatusColor(s: PrStatus): string {
  return s === 'open'
    ? 'text-emerald-600'
    : s === 'merged'
      ? 'text-violet-600'
      : 'text-[var(--color-text-faint)]'
}

export interface ReviewCounts {
  approved: number
  changes_requested: number
  commented: number
}

export interface PrListItem {
  id: number
  number: number
  title: string
  status: PrStatus
  source_branch: string
  target_branch: string
  author_id: number
  work_item_id: number | null
  created_at: string
  updated_at: string
  review_summary: ReviewCounts
  commit_count: number | null
}

export interface PrListResponse {
  page: number
  per_page: number
  has_more: boolean
  items: PrListItem[]
}

export interface ReviewSummaryItem {
  reviewer_id: number
  state: ReviewState
  created_at: string
  reviewer_user: ResolvedUser | null
}

export interface PrComment {
  id: number
  author_id: number
  file_path: string | null
  line_number: number | null
  commit_sha: string | null
  body: string
  resolved: boolean
  created_at: string
  author_user: ResolvedUser | null
}

export interface PrDetail {
  id: number
  repo_id: number
  project_id: number
  number: number
  title: string
  description: string | null
  source_branch: string
  target_branch: string
  status: PrStatus
  author_id: number
  work_item_id: number | null
  work_item_key: string | null
  merged_by: number | null
  merged_at: string | null
  merge_commit_sha: string | null
  created_at: string
  updated_at: string
  reviews: ReviewSummaryItem[]
  overview_comments: PrComment[]
  author_user: ResolvedUser | null
}

export interface CreatePrPayload {
  title: string
  description?: string
  source_branch: string
  target_branch?: string
  work_item_id?: number
}

export async function listPulls(
  repoId: number,
  q: { status?: PrStatus; page?: number } = {},
): Promise<PrListResponse> {
  const { data } = await client.get<PrListResponse>(`/repos/${repoId}/pulls`, { params: q })
  return data
}

export async function createPull(repoId: number, payload: CreatePrPayload): Promise<PrListItem> {
  const { data } = await client.post<PrListItem>(`/repos/${repoId}/pulls`, payload)
  return data
}

export async function getPull(prId: number): Promise<PrDetail> {
  const { data } = await client.get<PrDetail>(`/pulls/${prId}`)
  return data
}

export async function updatePull(
  prId: number,
  payload: Partial<{ title: string; description: string | null; target_branch: string; status: 'closed' }>,
): Promise<PrListItem> {
  const { data } = await client.patch<PrListItem>(`/pulls/${prId}`, payload)
  return data
}

export async function listPullCommits(prId: number): Promise<{ commits: CommitItem[] }> {
  const { data } = await client.get<{ commits: CommitItem[] }>(`/pulls/${prId}/commits`)
  return data
}

export async function getPullDiff(
  prId: number,
): Promise<{ source_branch: string; target_branch: string; files: FileDiff[] }> {
  const { data } = await client.get<{ source_branch: string; target_branch: string; files: FileDiff[] }>(
    `/pulls/${prId}/diff`,
  )
  return data
}

export async function createReview(
  prId: number,
  payload: { state: ReviewState; body?: string },
): Promise<ReviewSummaryItem> {
  const { data } = await client.post<ReviewSummaryItem>(`/pulls/${prId}/reviews`, payload)
  return data
}

export async function listPullComments(prId: number): Promise<PrComment[]> {
  const { data } = await client.get<PrComment[]>(`/pulls/${prId}/comments`)
  return data
}

export async function createComment(
  prId: number,
  payload: { body: string; file_path?: string; line_number?: number; commit_sha?: string },
): Promise<PrComment> {
  const { data } = await client.post<PrComment>(`/pulls/${prId}/comments`, payload)
  return data
}

/** 切换行内评论的已解决标记 */
export async function setCommentResolved(commentId: number, resolved: boolean): Promise<PrComment> {
  const { data } = await client.patch<PrComment>(`/pr-comments/${commentId}`, { resolved })
  return data
}

export type MergeStrategy = 'merge' | 'squash'

export interface MergeResult {
  status: 'merged'
  merge_commit_sha: string
  work_item_review_approved: boolean
}

export interface MergeConflictError {
  kind: 'conflict'
  files: string[]
}

/** 合并 PR。冲突时抛 { kind:'conflict', files } 供调用方弹专门对话框。strategy 默认 merge。 */
export async function mergePull(prId: number, strategy: MergeStrategy = 'merge'): Promise<MergeResult> {
  try {
    const { data } = await client.post<MergeResult>(
      `/pulls/${prId}/merge`,
      undefined,
      strategy === 'squash' ? { params: { strategy: 'squash' } } : undefined,
    )
    return data
  } catch (e) {
    const err = e as AxiosError<{ code?: string; details?: { conflict_files?: string[] } }>
    if (err.response?.status === 409 && err.response.data?.code === 'MERGE_CONFLICT') {
      const conflict: MergeConflictError = {
        kind: 'conflict',
        files: err.response.data.details?.conflict_files ?? [],
      }
      throw conflict
    }
    throw e
  }
}
