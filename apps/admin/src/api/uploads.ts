import client from './client'

export interface InlineUploadResp {
  url: string
  filename: string
  mime: string
  size_bytes: number
}

/** 上传单张图片到 inline 目录，返回可直接 `<img src>` 的相对 URL（/api/uploads/inline/...） */
export async function uploadInlineImage(file: File): Promise<InlineUploadResp> {
  const fd = new FormData()
  fd.append('file', file)
  const { data } = await client.post<InlineUploadResp>('/uploads/image', fd)
  return data
}

/** 拿到附件的浏览器可内联预览 URL（图片/PDF 等）。axios baseURL 已是 /api，这里返回绝对相对路径 */
export function previewUrl(attachmentId: number): string {
  return `/api/uploads/preview/${attachmentId}`
}
