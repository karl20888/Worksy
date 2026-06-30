import client from './client'

export interface Organization {
  id: number
  name: string
  slug: string
  description: string
  join_policy: 'open' | 'invite'
  org_role: 'org_admin' | 'member'
  created_at: string
}

export async function listOrganizations(): Promise<Organization[]> {
  const { data } = await client.get<Organization[]>('/organizations')
  return data
}

export async function createOrganization(input: {
  name: string
  join_policy?: 'open' | 'invite'
}): Promise<Organization> {
  const { data } = await client.post<Organization>('/organizations', input)
  return data
}

export async function updateOrganization(
  orgId: number,
  input: { name?: string; description?: string; join_policy?: 'open' | 'invite' },
): Promise<Organization> {
  const { data } = await client.patch<Organization>(`/organizations/${orgId}`, input)
  return data
}

export async function switchOrganization(orgId: number): Promise<{ token: string; org_id: number }> {
  const { data } = await client.post<{ token: string; org_id: number }>(
    '/auth/switch-org',
    { org_id: orgId },
  )
  return data
}

/** 凭邀请码加入组织（已登录用户） */
export async function joinOrganization(code: string): Promise<Organization> {
  const { data } = await client.post<Organization>('/organizations/join', { code })
  return data
}

// ── 成员管理（org_admin） ──

export interface OrgMember {
  user_id: number
  username: string
  display_name: string
  email: string
  org_role: string
  joined_at: string
}

export async function listOrgMembers(orgId: number): Promise<OrgMember[]> {
  const { data } = await client.get<OrgMember[]>(`/organizations/${orgId}/members`)
  return data
}

export async function removeOrgMember(orgId: number, userId: number): Promise<void> {
  await client.delete(`/organizations/${orgId}/members/${userId}`)
}

export async function updateOrgMemberRole(
  orgId: number,
  userId: number,
  orgRole: 'org_admin' | 'member',
): Promise<void> {
  await client.patch(`/organizations/${orgId}/members/${userId}`, { org_role: orgRole })
}

// ── 邀请码管理（org_admin） ──

export interface OrgInvite {
  id: number
  code: string
  created_by: number
  expires_at: string | null
  max_uses: number | null
  use_count: number
  created_at: string
}

export async function createOrgInvite(
  orgId: number,
  input: { expires_in_days?: number; max_uses?: number },
): Promise<OrgInvite> {
  const { data } = await client.post<OrgInvite>(`/organizations/${orgId}/invites`, input)
  return data
}

export async function listOrgInvites(orgId: number): Promise<OrgInvite[]> {
  const { data } = await client.get<OrgInvite[]>(`/organizations/${orgId}/invites`)
  return data
}

export async function revokeOrgInvite(orgId: number, inviteId: number): Promise<void> {
  await client.delete(`/organizations/${orgId}/invites/${inviteId}`)
}
