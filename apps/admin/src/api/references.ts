import client from './client'

// ============ 类型 ============

/** 可被引用的目标类型 */
export type RefType = 'work_item' | 'document' | 'drawing' | 'design' | 'repo_file'

/** mention-search 返回的候选项（人 或 内容引用） */
export interface MentionItem {
  kind: 'user' | 'reference'
  /** reference 的目标类型；user 为 null */
  type: RefType | null
  id: number
  /** 主标签：work_item.key / 标题 / display_name / 文件路径 */
  label: string
  /** 副标签：标题 / @username / 仓库名 */
  sublabel: string | null
  /** work_item 细分（story/task/bug），供 chip 配色 */
  item_type: string | null
  /** 完整 worksy token（user 为 null，前端走 @username） */
  token: string | null
  /** 仅 user */
  username: string | null
  avatar_url: string | null
}

export interface ResolvedRef {
  target_type: string
  target_id: number
  exists: boolean
  label: string | null
  title: string | null
  url_hint: string | null
  project_id: number | null
}

export interface Backlink {
  source_type: 'work_item' | 'comment' | 'document'
  source_id: number
  project_id: number
  label: string
  url_hint: string
  created_at: string
}

// ============ API ============

export async function mentionSearch(
  projectId: number,
  q: string,
  types?: string[],
  limit?: number,
): Promise<MentionItem[]> {
  const { data } = await client.get<{ items: MentionItem[] }>(
    `/projects/${projectId}/mention-search`,
    { params: { q, types: types?.join(','), limit } },
  )
  return data.items
}

/** 批量解析 type:id token（不含 repo_file），返回以 `type:id` 为键的映射 */
export async function resolveRefs(refs: string[]): Promise<Record<string, ResolvedRef>> {
  const unique = [...new Set(refs)].filter(Boolean)
  if (unique.length === 0) return {}
  const { data } = await client.get<ResolvedRef[]>('/references/resolve', {
    params: { refs: unique.join(',') },
  })
  const map: Record<string, ResolvedRef> = {}
  for (const r of data) map[`${r.target_type}:${r.target_id}`] = r
  return map
}

export async function getBacklinks(targetType: RefType, targetId: number): Promise<Backlink[]> {
  const { data } = await client.get<Backlink[]>('/references/backlinks', {
    params: { target_type: targetType, target_id: targetId },
  })
  return data
}

// ============ token 解析 / 构造 / 路由 ============

/** 匹配正文里的引用 token：`[label](worksy:...)`。group1=label，group2=href(worksy:...) */
export const WORKSY_LINK_RE = /\[([^\]]*)\]\((worksy:[^)\s]+)\)/g

export interface ParsedToken {
  type: RefType
  id: number
  /** repo_file 用 */
  ref?: string
  path?: string
}

/** 解析 `worksy:type:id` 或 `worksy:repo_file:id?ref=&path=` */
export function parseWorksyHref(href: string): ParsedToken | null {
  if (!href.startsWith('worksy:')) return null
  const body = href.slice('worksy:'.length)
  const qIdx = body.indexOf('?')
  const head = qIdx >= 0 ? body.slice(0, qIdx) : body
  const query = qIdx >= 0 ? body.slice(qIdx + 1) : ''
  const colon = head.indexOf(':')
  if (colon < 0) return null
  const type = head.slice(0, colon) as RefType
  const id = Number(head.slice(colon + 1))
  if (!Number.isFinite(id)) return null
  if (type === 'repo_file') {
    let ref: string | undefined
    let path: string | undefined
    for (const kv of query.split('&')) {
      const eq = kv.indexOf('=')
      if (eq < 0) continue
      const k = kv.slice(0, eq)
      const v = kv.slice(eq + 1)
      if (k === 'ref') ref = decodeURIComponent(v)
      else if (k === 'path') path = decodeURIComponent(v)
    }
    if (!path) return null
    return { type, id, ref, path }
  }
  return { type, id }
}

/** percent-encode 路径/ref 嵌入 token（与后端 encode_path 对齐：保留 a-zA-Z0-9/._-） */
export function encodeRefPath(s: string): string {
  let out = ''
  for (const ch of new TextEncoder().encode(s)) {
    const c = ch
    const keep =
      (c >= 0x30 && c <= 0x39) || // 0-9
      (c >= 0x41 && c <= 0x5a) || // A-Z
      (c >= 0x61 && c <= 0x7a) || // a-z
      c === 0x2f /* / */ ||
      c === 0x2e /* . */ ||
      c === 0x5f /* _ */ ||
      c === 0x2d /* - */
    out += keep ? String.fromCharCode(c) : '%' + c.toString(16).toUpperCase().padStart(2, '0')
  }
  return out
}

/** 构造一个代码文件引用 token */
export function buildRepoFileToken(repoId: number, ref: string, path: string): string {
  return `worksy:repo_file:${repoId}?ref=${encodeRefPath(ref)}&path=${encodeRefPath(path)}`
}

/** token → 应用内路由 path 字符串（供 router.push）。projectId 用于需要项目上下文的目标 */
export function refToPath(tok: ParsedToken, projectId: number): string | null {
  switch (tok.type) {
    case 'work_item':
      return `/work-items/${tok.id}`
    case 'document':
      return `/projects/${projectId}/docs?doc=${tok.id}`
    case 'drawing':
      return `/projects/${projectId}/drawings/${tok.id}`
    case 'design':
      return `/projects/${projectId}/designs/${tok.id}`
    case 'repo_file':
      return (
        `/projects/${projectId}/code/${tok.id}` +
        `?ref=${encodeURIComponent(tok.ref ?? '')}&path=${encodeURIComponent(tok.path ?? '')}`
      )
    default:
      return null
  }
}
