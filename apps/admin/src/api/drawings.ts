import client from './client'

export type DrawingTargetType = 'requirement' | 'work_item' | 'wiki_page'

export interface DrawingListItem {
  id: number
  project_id: number
  key: string
  title: string
  thumbnail_url: string | null
  author_id: number
  created_at: string
  updated_at: string
}

export interface DrawingDetail extends DrawingListItem {
  content_json: {
    elements?: unknown[]
    appState?: Record<string, unknown>
    files?: Record<string, unknown>
  }
}

export interface DrawingRevisionListItem {
  id: number
  title_snap: string
  note: string | null
  snapshotted_by: number
  created_at: string
}

export interface DrawingRevisionDetail extends DrawingRevisionListItem {
  drawing_id: number
  content_json_snap: {
    elements?: unknown[]
    appState?: Record<string, unknown>
    files?: Record<string, unknown>
  }
}

export interface DrawingLinkItem {
  target_type: DrawingTargetType
  target_id: number
  target_key: string
  target_title: string
  linked_by: number
  linked_at: string
}

export interface LinkedDrawing {
  drawing_id: number
  key: string
  title: string
  thumbnail_url: string | null
  linked_by: number
  linked_at: string
}

// CRUD
export async function listDrawings(
  projectId: number,
  q: { q?: string; author?: number } = {},
): Promise<DrawingListItem[]> {
  const { data } = await client.get<DrawingListItem[]>(`/projects/${projectId}/drawings`, { params: q })
  return data
}
export async function getDrawing(id: number): Promise<DrawingDetail> {
  const { data } = await client.get<DrawingDetail>(`/drawings/${id}`)
  return data
}
export async function createDrawing(
  projectId: number,
  payload: { title?: string } = {},
): Promise<DrawingDetail> {
  const { data } = await client.post<DrawingDetail>(`/projects/${projectId}/drawings`, payload)
  return data
}
export async function updateDrawing(
  id: number,
  payload: Partial<{ title: string; content_json: unknown }>,
): Promise<DrawingDetail> {
  const { data } = await client.patch<DrawingDetail>(`/drawings/${id}`, payload)
  return data
}
export async function deleteDrawing(id: number): Promise<void> {
  await client.delete(`/drawings/${id}`)
}

// Snapshot
export async function snapshotDrawing(id: number, note?: string): Promise<DrawingRevisionDetail> {
  const { data } = await client.post<DrawingRevisionDetail>(`/drawings/${id}/snapshot`, { note })
  return data
}
export async function listRevisions(id: number): Promise<DrawingRevisionListItem[]> {
  const { data } = await client.get<DrawingRevisionListItem[]>(`/drawings/${id}/revisions`)
  return data
}
export async function getRevision(rid: number): Promise<DrawingRevisionDetail> {
  const { data } = await client.get<DrawingRevisionDetail>(`/drawing-revisions/${rid}`)
  return data
}

// Links
export async function listDrawingLinks(id: number): Promise<DrawingLinkItem[]> {
  const { data } = await client.get<DrawingLinkItem[]>(`/drawings/${id}/links`)
  return data
}
export async function addDrawingLink(
  id: number, target_type: DrawingTargetType, target_id: number,
): Promise<void> {
  await client.post(`/drawings/${id}/links`, { target_type, target_id })
}
export async function removeDrawingLink(
  id: number, target_type: DrawingTargetType, target_id: number,
): Promise<void> {
  await client.delete(`/drawings/${id}/links/${target_type}/${target_id}`)
}

// Reverse
export async function listRequirementDrawings(reqId: number): Promise<LinkedDrawing[]> {
  const { data } = await client.get<LinkedDrawing[]>(`/requirements/${reqId}/drawings`)
  return data
}
export async function listWorkItemDrawings(wiId: number): Promise<LinkedDrawing[]> {
  const { data } = await client.get<LinkedDrawing[]>(`/work-items/${wiId}/drawings`)
  return data
}
export async function listWikiPageDrawings(wpId: number): Promise<LinkedDrawing[]> {
  const { data } = await client.get<LinkedDrawing[]>(`/wiki-pages/${wpId}/drawings`)
  return data
}

// Thumbnail
export async function uploadThumbnail(id: number, blob: Blob): Promise<void> {
  const fd = new FormData()
  fd.append('file', blob, `drw-${id}.png`)
  await client.post(`/drawings/${id}/thumbnail`, fd)
}

/**
 * 取缩略图：用 axios(带 token) 拉 blob 再 createObjectURL 喂 <img>，
 * 避开原生 <img src> 丢失 Authorization 导致 401 裂开（与 PreviewDialog/attachments 同模式）。
 * 调用方负责在合适时机 URL.revokeObjectURL 释放。
 */
export async function fetchThumbnailObjectUrl(id: number): Promise<string> {
  const { data } = await client.get<Blob>(`/drawings/${id}/thumbnail`, { responseType: 'blob' })
  return URL.createObjectURL(data)
}
