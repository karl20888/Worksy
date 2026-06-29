import client from './client'

export interface PublicUser {
  id: number
  username: string
  email: string
  display_name: string
  avatar_url: string | null
  system_role: 'super_admin' | 'member'
  is_active: boolean
  preferences: Record<string, unknown>
}

export interface AuthResponse {
  token: string
  user: PublicUser
}

export interface RegisterPayload {
  username: string
  email: string
  password: string
  display_name: string
  /** "create" 创建组织 | "join" 凭邀请码加入 */
  org_mode?: 'create' | 'join'
  /** org_mode="create" 时必填：新组织名称 */
  org_name?: string
  /** org_mode="create" 时可选：组织 slug（不填后端自动从 name 推导） */
  org_slug?: string
  /** org_mode="join" 时必填：邀请码 */
  invite_code?: string
}

export interface LoginPayload {
  account: string
  password: string
}

export async function register(payload: RegisterPayload) {
  const { data } = await client.post<AuthResponse>('/auth/register', payload)
  return data
}

export async function login(payload: LoginPayload) {
  const { data } = await client.post<AuthResponse>('/auth/login', payload)
  return data
}

export async function fetchMe() {
  const { data } = await client.get<PublicUser>('/auth/me')
  return data
}

export interface UpdateMePayload {
  display_name?: string
  email?: string
  /** 空串 = 清除头像；只接受本站 /api/uploads/inline/ 前缀 */
  avatar_url?: string
}

export async function updateMe(payload: UpdateMePayload) {
  const { data } = await client.patch<PublicUser>('/auth/me', payload)
  return data
}

export async function updatePreference(key: string, value: unknown): Promise<void> {
  await client.patch('/auth/me/preferences', { key, value })
}

export async function changePassword(oldPassword: string, newPassword: string) {
  await client.post('/auth/me/password', {
    old_password: oldPassword,
    new_password: newPassword,
  })
}
