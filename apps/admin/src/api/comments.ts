import client from './client'

export type CommentTargetType = 'work_item' | 'document'

export interface Comment {
  id: number
  target_type: CommentTargetType
  target_id: number
  project_id: number
  author_id: number
  author_name: string
  author_username: string
  author_avatar: string | null
  content: string
  mentioned_user_ids: number[]
  created_at: string
  updated_at: string
}

export async function listComments(targetType: CommentTargetType, targetId: number) {
  const { data } = await client.get<Comment[]>('/comments', {
    params: { target_type: targetType, target_id: targetId },
  })
  return data
}

export async function createComment(
  targetType: CommentTargetType,
  targetId: number,
  content: string,
) {
  const { data } = await client.post<Comment>('/comments', {
    target_type: targetType,
    target_id: targetId,
    content,
  })
  return data
}

export async function updateComment(id: number, content: string) {
  const { data } = await client.patch<Comment>(`/comments/${id}`, { content })
  return data
}

export async function deleteComment(id: number) {
  await client.delete(`/comments/${id}`)
}

/** 把评论内容里的 @username 渲染成可视化的高亮 span 文本（输出 HTML 字符串） */
export function renderCommentHtml(content: string): string {
  const escaped = content
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
  return escaped.replace(
    /(^|[^A-Za-z0-9_])@([A-Za-z0-9_-]+)/g,
    (_, prefix, username) => `${prefix}<span class="mention">@${username}</span>`,
  )
}
