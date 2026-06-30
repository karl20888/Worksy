import client from './client'
import type { ProjectRole } from './projects'

export interface Member {
  user_id: number
  username: string
  display_name: string
  email: string
  avatar_url: string | null
  role: ProjectRole
  role_definition_id: number | null
  joined_at: string
}

export interface UserBrief {
  id: number
  username: string
  display_name: string
  email: string
  avatar_url: string | null
}

export const ROLE_LABELS: Record<ProjectRole, string> = {
  owner: 'Owner',
  pm: '项目经理',
  dev: '开发',
  qa: '测试',
  po: '产品',
  guest: '访客',
}

export async function listMembers(projectId: number) {
  const { data } = await client.get<Member[]>(`/projects/${projectId}/members`)
  return data
}

export async function addMember(
  projectId: number,
  payload: { user_id: number; role: ProjectRole; role_definition_id?: number },
) {
  const { data } = await client.post<Member>(`/projects/${projectId}/members`, payload)
  return data
}

export async function updateMemberRole(
  projectId: number,
  userId: number,
  params: { role?: ProjectRole; role_definition_id?: number },
) {
  await client.patch(`/projects/${projectId}/members/${userId}`, params)
}

export async function removeMember(projectId: number, userId: number) {
  await client.delete(`/projects/${projectId}/members/${userId}`)
}

export async function searchUsers(q?: string) {
  const { data } = await client.get<UserBrief[]>('/users', { params: { q } })
  return data
}
