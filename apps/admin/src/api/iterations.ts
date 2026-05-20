import client from './client'

export type IterationStatus = 'planned' | 'active' | 'closed'

export interface Iteration {
  id: number
  project_id: number
  name: string
  goal: string | null
  start_date: string // YYYY-MM-DD
  end_date: string
  status: IterationStatus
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
