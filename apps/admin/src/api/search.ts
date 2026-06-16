import client from './client'

export interface ProjectHit {
  id: number
  key: string
  name: string
  description: string | null
}

export interface WorkItemHit {
  id: number
  project_id: number
  project_key: string
  key: string
  title: string
  type: 'story' | 'task' | 'bug'
  status: 'backlog' | 'doing' | 'reviewing' | 'done'
  priority: 'p0' | 'p1' | 'p2' | 'p3'
}

export interface DocumentHit {
  id: number
  project_id: number
  project_key: string
  title: string
  kind: 'doc' | 'folder'
}

export interface RepoHit {
  id: number
  project_id: number
  project_key: string
  slug: string
  name: string
  description: string | null
}

export interface UserHit {
  id: number
  username: string
  display_name: string
  email: string
}

export interface SearchHits {
  query: string
  projects: ProjectHit[]
  work_items: WorkItemHit[]
  documents: DocumentHit[]
  repos: RepoHit[]
  users: UserHit[]
  total: number
}

export async function globalSearch(q: string, limit = 8): Promise<SearchHits> {
  const { data } = await client.get<SearchHits>('/search', { params: { q, limit } })
  return data
}

/** 把扁平结果展开成线性的可键盘导航列表 */
export interface HitRow {
  kind: 'project' | 'work_item' | 'document' | 'repo' | 'user'
  id: string // 唯一 key
  /** 跳转目标 vue-router 路径 */
  to: string
  /** UI 字段 */
  title: string
  subtitle: string
  badge?: string
  badgeColor?: string
  iconEmoji: string
}

const TYPE_EMOJI: Record<WorkItemHit['type'], string> = {
  story: '📌',
  task: '✅',
  bug: '🐛',
}

const STATUS_LABEL: Record<WorkItemHit['status'], string> = {
  backlog: '待办',
  doing: '进行中',
  reviewing: '待评审',
  done: '已完成',
}

export function flattenHits(hits: SearchHits): HitRow[] {
  const rows: HitRow[] = []
  for (const p of hits.projects) {
    rows.push({
      kind: 'project',
      id: `p-${p.id}`,
      to: `/projects/${p.id}`,
      title: p.name,
      subtitle: p.description || `项目 · ${p.key}`,
      badge: p.key,
      iconEmoji: '📁',
    })
  }
  for (const w of hits.work_items) {
    rows.push({
      kind: 'work_item',
      id: `w-${w.id}`,
      to: `/projects/${w.project_id}/list`,
      title: w.title,
      subtitle: `${w.key} · ${STATUS_LABEL[w.status]} · ${w.priority.toUpperCase()}`,
      badge: w.project_key,
      iconEmoji: TYPE_EMOJI[w.type] ?? '📌',
    })
  }
  for (const d of hits.documents) {
    rows.push({
      kind: 'document',
      id: `d-${d.id}`,
      to: `/projects/${d.project_id}/docs`,
      title: d.title,
      subtitle: `${d.kind === 'folder' ? '目录' : '文档'} · ${d.project_key}`,
      badge: d.project_key,
      iconEmoji: d.kind === 'folder' ? '📂' : '📄',
    })
  }
  for (const r of hits.repos) {
    rows.push({
      kind: 'repo',
      id: `r-${r.id}`,
      to: `/projects/${r.project_id}/code/${r.id}`,
      title: r.name,
      subtitle: r.description || `仓库 · ${r.slug}`,
      badge: r.project_key,
      iconEmoji: '📦',
    })
  }
  for (const u of hits.users) {
    rows.push({
      kind: 'user',
      id: `u-${u.id}`,
      to: '/',
      title: u.display_name,
      subtitle: `@${u.username} · ${u.email}`,
      iconEmoji: '👤',
    })
  }
  return rows
}
