import client from './client'
import type { ResolvedUser } from './repos'
import type { Attachment } from './attachments'

export interface ReleaseItem {
  id: number
  repo_id: number
  tag_name: string
  name: string
  body: string | null
  is_prerelease: boolean
  created_by: number
  author: ResolvedUser | null
  asset_count: number
  created_at: string
  updated_at: string
}

export interface ReleaseDetail extends ReleaseItem {
  assets: Attachment[]
}

export interface CreateReleasePayload {
  tag_name: string
  name: string
  body?: string
  is_prerelease?: boolean
}

export interface UpdateReleasePayload {
  name?: string
  body?: string
  is_prerelease?: boolean
}

export async function listReleases(repoId: number): Promise<ReleaseItem[]> {
  const { data } = await client.get<ReleaseItem[]>(`/repos/${repoId}/releases`)
  return data
}

export async function getRelease(id: number): Promise<ReleaseDetail> {
  const { data } = await client.get<ReleaseDetail>(`/releases/${id}`)
  return data
}

export async function createRelease(
  repoId: number,
  payload: CreateReleasePayload,
): Promise<ReleaseItem> {
  const { data } = await client.post<ReleaseItem>(`/repos/${repoId}/releases`, payload)
  return data
}

export async function updateRelease(
  id: number,
  payload: UpdateReleasePayload,
): Promise<ReleaseItem> {
  const { data } = await client.patch<ReleaseItem>(`/releases/${id}`, payload)
  return data
}

export async function deleteRelease(id: number): Promise<void> {
  await client.delete(`/releases/${id}`)
}
