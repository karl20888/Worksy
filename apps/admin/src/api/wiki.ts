import client from './client'

export type WikiSlug = 'vision' | 'personas' | 'feature-matrix' | 'roadmap' | 'competitive'

export interface WikiPage {
  id: number
  slug: WikiSlug
  title: string
  content: string | null
  updated_by: number | null
  updated_at: string
}

export interface UpdateWikiPagePayload {
  title?: string
  content?: string
}

/** 5 个页面元数据，slug 顺序与后端 WIKI_SLUGS 一致 */
export const WIKI_PAGES: { slug: WikiSlug; title: string; icon: string }[] = [
  { slug: 'vision', title: '产品定位', icon: 'compass' },
  { slug: 'personas', title: '用户画像', icon: 'users' },
  { slug: 'feature-matrix', title: '功能矩阵', icon: 'layout-grid' },
  { slug: 'roadmap', title: '版本规划', icon: 'milestone' },
  { slug: 'competitive', title: '竞品分析', icon: 'swords' },
]

export async function listWikiPages(projectId: number) {
  const { data } = await client.get<WikiPage[]>(`/projects/${projectId}/wiki/pages`)
  return data
}

export async function updateWikiPage(
  projectId: number,
  slug: WikiSlug,
  payload: UpdateWikiPagePayload,
) {
  const { data } = await client.patch<WikiPage>(
    `/projects/${projectId}/wiki/pages/${slug}`,
    payload,
  )
  return data
}
