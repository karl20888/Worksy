import client from './client'

export type ProjectStatus = 'active' | 'archived'
export type ProjectRole = 'owner' | 'pm' | 'dev' | 'qa' | 'po' | 'guest'

export interface Project {
  id: number
  key: string
  name: string
  description: string | null
  status: ProjectStatus
  owner_id: number
  created_at: string
  updated_at: string
  my_role: ProjectRole | null
}

export interface CreateProjectPayload {
  key: string
  name: string
  description?: string
}

export interface UpdateProjectPayload {
  name?: string
  description?: string
  status?: ProjectStatus
}

export async function listProjects() {
  const { data } = await client.get<Project[]>('/projects')
  return data
}

export async function createProject(payload: CreateProjectPayload) {
  const { data } = await client.post<Project>('/projects', payload)
  return data
}

export async function getProject(id: number) {
  const { data } = await client.get<Project>(`/projects/${id}`)
  return data
}

export async function updateProject(id: number, payload: UpdateProjectPayload) {
  const { data } = await client.patch<Project>(`/projects/${id}`, payload)
  return data
}

export async function deleteProject(id: number) {
  await client.delete(`/projects/${id}`)
}
