import client from './client'

export type DocumentKind = 'doc' | 'folder' | 'file'

export interface DocumentBrief {
  id: number
  project_id: number
  parent_id: number | null
  title: string
  kind: DocumentKind
  version: number
  author_id: number
  sort_order: number
  created_at: string
  updated_at: string
  // 资料库文件节点元信息（kind="file" 才有）
  attachment_id?: number
  mime?: string
  size_bytes?: number
}

export interface DocumentDetail extends DocumentBrief {
  content: string | null
}

export interface RevisionView {
  id: number
  document_id: number
  version: number
  author_id: number
  note: string | null
  created_at: string
}

export interface RevisionDetail extends RevisionView {
  content: string
}

export interface CreateDocumentPayload {
  title: string
  kind?: DocumentKind
  parent_id?: number | null
  content?: string
}

export interface UpdateDocumentPayload {
  title?: string
  parent_id?: number | null
  content?: string
  save_revision?: boolean
  revision_note?: string
  sort_order?: number
}

export async function listDocuments(projectId: number) {
  const { data } = await client.get<DocumentBrief[]>(`/projects/${projectId}/documents`)
  return data
}

export async function createDocument(projectId: number, payload: CreateDocumentPayload) {
  const { data } = await client.post<DocumentDetail>(`/projects/${projectId}/documents`, payload)
  return data
}

/** 上传一个文件作为资料库节点（kind="file"）。parentId 不传则落根目录。 */
export async function uploadDocumentFile(
  projectId: number,
  file: File,
  parentId?: number | null,
) {
  const fd = new FormData()
  fd.append('file', file)
  const { data } = await client.post<DocumentBrief>(
    `/projects/${projectId}/documents/upload`,
    fd,
    {
      params: parentId != null ? { parent_id: parentId } : undefined,
      headers: { 'Content-Type': 'multipart/form-data' },
    },
  )
  return data
}

export async function getDocument(id: number) {
  const { data } = await client.get<DocumentDetail>(`/documents/${id}`)
  return data
}

export async function updateDocument(id: number, payload: UpdateDocumentPayload) {
  const { data } = await client.patch<DocumentDetail>(`/documents/${id}`, payload)
  return data
}

export async function deleteDocument(id: number) {
  await client.delete(`/documents/${id}`)
}

export async function listRevisions(documentId: number) {
  const { data } = await client.get<RevisionView[]>(`/documents/${documentId}/revisions`)
  return data
}

export async function getRevision(revId: number) {
  const { data } = await client.get<RevisionDetail>(`/document-revisions/${revId}`)
  return data
}

// 工具：把扁平 documents 数组拼成目录树
export interface DocumentTreeNode extends DocumentBrief {
  children: DocumentTreeNode[]
}

export function buildTree(docs: DocumentBrief[]): DocumentTreeNode[] {
  const map = new Map<number, DocumentTreeNode>()
  for (const d of docs) {
    map.set(d.id, { ...d, children: [] })
  }
  const roots: DocumentTreeNode[] = []
  for (const node of map.values()) {
    if (node.parent_id == null) {
      roots.push(node)
    } else {
      const parent = map.get(node.parent_id)
      if (parent) parent.children.push(node)
      else roots.push(node) // 孤儿挂到根
    }
  }
  // 排序：folder 排最前，doc / file 同级按 sort_order 再 id
  const rank = (k: DocumentKind) => (k === 'folder' ? 0 : 1)
  const sortFn = (a: DocumentTreeNode, b: DocumentTreeNode) => {
    const ra = rank(a.kind)
    const rb = rank(b.kind)
    if (ra !== rb) return ra - rb
    if (a.sort_order !== b.sort_order) return a.sort_order - b.sort_order
    return a.id - b.id
  }
  const recur = (nodes: DocumentTreeNode[]) => {
    nodes.sort(sortFn)
    for (const n of nodes) recur(n.children)
  }
  recur(roots)
  return roots
}
