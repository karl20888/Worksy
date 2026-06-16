import client from './client'

export interface DesignListItem {
  id: number
  project_id: number
  key: string
  title: string
  thumbnail_url: string | null
  author_id: number
  created_at: string
  updated_at: string
}

export interface DesignDetail extends DesignListItem {
  // OpenPencil 文档内容（结构由编辑器自描述，前端不强约束）
  content_json: Record<string, unknown>
}

// CRUD
export async function listDesigns(
  projectId: number,
  q: { q?: string; author?: number } = {},
): Promise<DesignListItem[]> {
  const { data } = await client.get<DesignListItem[]>(`/projects/${projectId}/designs`, { params: q })
  return data
}
export async function getDesign(id: number): Promise<DesignDetail> {
  const { data } = await client.get<DesignDetail>(`/designs/${id}`)
  return data
}
export async function createDesign(
  projectId: number,
  payload: { title?: string } = {},
): Promise<DesignDetail> {
  const { data } = await client.post<DesignDetail>(`/projects/${projectId}/designs`, payload)
  return data
}
export async function updateDesign(
  id: number,
  payload: Partial<{ title: string; content_json: unknown }>,
): Promise<DesignDetail> {
  const { data } = await client.patch<DesignDetail>(`/designs/${id}`, payload)
  return data
}
export async function deleteDesign(id: number): Promise<void> {
  await client.delete(`/designs/${id}`)
}

// Thumbnail
export async function uploadThumbnail(id: number, blob: Blob): Promise<void> {
  const fd = new FormData()
  fd.append('file', blob, `dsn-${id}.png`)
  await client.post(`/designs/${id}/thumbnail`, fd)
}

/**
 * 取缩略图：用 axios(带 token) 拉 blob 再 createObjectURL 喂 <img>，
 * 避开原生 <img src> 丢失 Authorization 导致 401（与 drawings/attachments 同模式）。
 * 调用方负责在合适时机 URL.revokeObjectURL 释放。
 */
export async function fetchThumbnailObjectUrl(id: number): Promise<string> {
  const { data } = await client.get<Blob>(`/designs/${id}/thumbnail`, { responseType: 'blob' })
  return URL.createObjectURL(data)
}

export interface DesignAiConfig {
  configured: boolean
  protocol: string
  model: string
  base_path: string
}
/** 取「设计 AI」配置：前端据此把 OpenPencil 指向 Worksy LLM 代理（真实 key 不回传，用自己的 JWT 当 key）。 */
export async function getDesignAiConfig(): Promise<DesignAiConfig> {
  const { data } = await client.get<DesignAiConfig>('/ai/design-config')
  return data
}
