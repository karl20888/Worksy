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

/**
 * 附件预览的根相对路径。
 *
 * ⚠️ 注意：后端 preview endpoint 需要 Bearer Token 鉴权，
 * 浏览器原生的 `<img src>` / `<video src>` 等标签无法携带 Authorization 头，
 * 直接使用会得到 401。
 *
 * 正确用法：用 `fetch(previewUrl(id), { headers: { Authorization } })`
 * 拿到 Blob 之后通过 `URL.createObjectURL(blob)` 喂给元素 src。
 * PreviewDialog 组件已经做了这个封装。
 */
export function previewUrl(attachmentId: number): string {
  return `/api/uploads/preview/${attachmentId}`
}
