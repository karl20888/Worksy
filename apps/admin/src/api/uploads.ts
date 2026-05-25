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
