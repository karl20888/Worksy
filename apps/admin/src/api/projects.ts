import client from './client'

export type ProjectStatus = 'active' | 'archived'
export type ProjectRole = 'owner' | 'pm' | 'dev' | 'qa' | 'po' | 'guest'

/** 看板列 WIP 限制；缺失键代表不限制 */
export type WipLimits = Partial<Record<'backlog' | 'doing' | 'reviewing' | 'done', number>>

/** DoD 默认模板：字符串数组 */
export type DodTemplate = string[]

export interface Project {
  id: number
  key: string
  name: string
  description: string | null
  status: ProjectStatus
  owner_id: number
  wip_limits: WipLimits | null
  dod_template: DodTemplate | null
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
  wip_limits?: WipLimits
  dod_template?: DodTemplate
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

// ── 项目角色覆盖 ──

export interface ProjectRoleOverride {
  id: number
  project_id: number
  role_definition_id: number
  role_name: string
  role_description: string
  is_default: boolean
  template_permissions: string[]
  overridden_permissions: string[] | null
  created_at: string
  updated_at: string
}

export async function getProjectRoleOverrides(projectId: number) {
  const { data } = await client.get<ProjectRoleOverride[]>(
    `/projects/${projectId}/role-overrides`,
  )
  return data
}

export async function upsertProjectRoleOverride(
  projectId: number,
  roleDefId: number,
  permissions: string[],
) {
  const { data } = await client.put<ProjectRoleOverride>(
    `/projects/${projectId}/role-overrides/${roleDefId}`,
    { permissions },
  )
  return data
}

export async function deleteProjectRoleOverride(
  projectId: number,
  roleDefId: number,
) {
  await client.delete(`/projects/${projectId}/role-overrides/${roleDefId}`)
}
