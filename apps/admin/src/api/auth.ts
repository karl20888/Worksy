import client from './client'

export interface PublicUser {
  id: number
  username: string
  email: string
  display_name: string
  avatar_url: string | null
  system_role: 'super_admin' | 'member'
  is_active: boolean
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
