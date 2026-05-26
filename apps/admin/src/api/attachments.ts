import client from './client'

export type AttachmentTarget = 'work_item' | 'document' | 'requirement' | 'wiki_page' | 'test_case' | 'test_run'

export interface Attachment {
  id: number
  project_id: number
  target_type: AttachmentTarget
  target_id: number
  filename: string
  mime: string
  size_bytes: number
  uploader_id: number
  created_at: string
}

export async function listAttachments(targetType: AttachmentTarget, targetId: number) {
  const { data } = await client.get<Attachment[]>('/attachments', {
    params: { target_type: targetType, target_id: targetId },
  })
  return data
}

export async function uploadAttachment(
  targetType: AttachmentTarget,
  targetId: number,
  file: File,
) {
  const fd = new FormData()
  fd.append('file', file)
  const { data } = await client.post<Attachment>('/attachments', fd, {
    params: { target_type: targetType, target_id: targetId },
    headers: { 'Content-Type': 'multipart/form-data' },
  })
  return data
}

export async function deleteAttachment(id: number) {
  await client.delete(`/attachments/${id}`)
}

export function downloadUrl(id: number) {
  const token = localStorage.getItem('worksy_token') ?? ''
  // 通过查询参数携带 token 不安全，这里返回一个带 Authorization 的 fetch 函数
  return { url: `/api/attachments/${id}/download`, token }
}

/** 触发浏览器下载（用 fetch + blob，避开 anchor 标签丢失 Authorization） */
export async function downloadAttachment(id: number, filename: string) {
  const { url, token } = downloadUrl(id)
  const resp = await fetch(url, { headers: { Authorization: `Bearer ${token}` } })
  if (!resp.ok) throw new Error(`下载失败: ${resp.status}`)
  const blob = await resp.blob()
  const a = document.createElement('a')
  const objectUrl = URL.createObjectURL(blob)
  a.href = objectUrl
  a.download = filename
  document.body.appendChild(a)
  a.click()
  a.remove()
  URL.revokeObjectURL(objectUrl)
}

export function humanSize(bytes: number) {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`
  return `${(bytes / 1024 / 1024 / 1024).toFixed(2)} GB`
}
