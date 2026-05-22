import client from './client'

export type IterationStatus = 'planned' | 'active' | 'closed'

export interface IterationStats {
  total_count: number
  done_count: number
  total_points: number
  done_points: number
  progress: number // 0-100
}

export interface Iteration {
  id: number
  project_id: number
  name: string
  goal: string | null
  start_date: string // YYYY-MM-DD
  end_date: string
  status: IterationStatus
  committed_points_snapshot: number | null
  stats: IterationStats
  created_at: string
  updated_at: string
}

export interface CreateIterationPayload {
  name: string
  goal?: string
  start_date: string
  end_date: string
}

export interface UpdateIterationPayload {
  name?: string
  goal?: string
  start_date?: string
  end_date?: string
  status?: IterationStatus
}

export interface CloseIterationResponse {
  iteration: Iteration
  unfinished_count: number
}

export async function listIterations(projectId: number) {
  const { data } = await client.get<Iteration[]>(`/projects/${projectId}/iterations`)
  return data
}

export async function createIteration(projectId: number, payload: CreateIterationPayload) {
  const { data } = await client.post<Iteration>(`/projects/${projectId}/iterations`, payload)
  return data
}

export async function getIteration(id: number) {
  const { data } = await client.get<Iteration>(`/iterations/${id}`)
  return data
}

export async function updateIteration(id: number, payload: UpdateIterationPayload) {
  const { data } = await client.patch<Iteration>(`/iterations/${id}`, payload)
  return data
}

export async function deleteIteration(id: number) {
  await client.delete(`/iterations/${id}`)
}

/** 启动迭代：planned → active，并回填承诺点数快照 */
export async function startIteration(id: number) {
  const { data } = await client.post<Iteration>(`/iterations/${id}/start`)
  return data
}

/** 关闭迭代：active → closed，返回未完成项数供前端提示 */
export async function closeIteration(id: number) {
  const { data } = await client.post<CloseIterationResponse>(`/iterations/${id}/close`)
  return data
}
