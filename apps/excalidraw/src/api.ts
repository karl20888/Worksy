const API = '' // same-origin

function getParam(name: string): string {
  const u = new URL(window.location.href)
  return u.searchParams.get(name) ?? ''
}

const TOKEN = getParam('token')

export function getDrawingId(): number {
  return Number(getParam('id'))
}

interface ApiInit {
  method?: string
  body?: unknown
}

async function call<T>(path: string, init: ApiInit = {}): Promise<T> {
  const resp = await fetch(`${API}/api${path}`, {
    method: init.method ?? 'GET',
    headers: {
      'Content-Type': 'application/json',
      ...(TOKEN ? { Authorization: `Bearer ${TOKEN}` } : {}),
    },
    body: init.body !== undefined ? JSON.stringify(init.body) : undefined,
  })
  if (!resp.ok) throw new Error(`HTTP ${resp.status}`)
  return resp.json() as Promise<T>
}

export interface DrawingDetail {
  id: number
  project_id: number
  key: string
  title: string
  content_json: {
    elements?: unknown[]
    appState?: Record<string, unknown>
    files?: Record<string, unknown>
  }
  thumbnail_url: string | null
  author_id: number
  created_at: string
  updated_at: string
}

export async function fetchDrawing(id: number): Promise<DrawingDetail> {
  return call<DrawingDetail>(`/drawings/${id}`)
}

export async function patchDrawing(
  id: number,
  body: { content_json: unknown },
): Promise<DrawingDetail> {
  return call<DrawingDetail>(`/drawings/${id}`, { method: 'PATCH', body })
}
