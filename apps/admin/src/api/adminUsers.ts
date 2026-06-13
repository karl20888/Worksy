import client from './client'

export interface AdminUser {
  id: number
  username: string
  email: string
  display_name: string
  avatar_url: string | null
  system_role: 'super_admin' | 'member'
  is_active: boolean
  last_login_at: string | null
  created_at: string
}

export interface ListUsersParams {
  page?: number
  per_page?: number
  q?: string
  is_active?: boolean
}

export interface ListUsersResp {
  items: AdminUser[]
  total: number
  page: number
  per_page: number
}

export async function listUsers(params: ListUsersParams = {}) {
  const { data } = await client.get<ListUsersResp>('/admin/users', { params })
  return data
}

export interface CreateUserPayload {
  username: string
  email: string
  password: string
  display_name: string
  system_role?: 'super_admin' | 'member'
}

export async function createUser(payload: CreateUserPayload) {
  const { data } = await client.post<AdminUser>('/admin/users', payload)
  return data
}

export interface UpdateUserPayload {
  is_active?: boolean
  system_role?: 'super_admin' | 'member'
  new_password?: string
}

export async function updateUser(id: number, payload: UpdateUserPayload) {
  const { data } = await client.patch<AdminUser>(`/admin/users/${id}`, payload)
  return data
}
