import client from './client'

export interface CurrentIterationBrief {
  id: number
  name: string
  start_date: string
  end_date: string
  status: string
}

export interface OverviewProjectRow {
  id: number
  key: string
  name: string
  status: string
  member_count: number
  total: number
  backlog: number
  doing: number
  reviewing: number
  done: number
  bug_open: number
  progress: number
  current_iteration: CurrentIterationBrief | null
}

export interface OverviewTotals {
  projects: number
  total_work_items: number
  done: number
  open_bugs: number
  progress: number
}

export interface OverviewResponse {
  projects: OverviewProjectRow[]
  totals: OverviewTotals
}

export interface GanttBar {
  id: number
  key: string
  title: string
  start: string
  end: string
  type: string
  status: string
  priority: string
  assignee_id: number | null
  project_id: number
  project_key: string
}

export interface GanttRow {
  id: string
  label: string
  bars: GanttBar[]
}

export interface GanttResponse {
  rows: GanttRow[]
  min_date: string | null
  max_date: string | null
}

export type GanttScope = 'project' | 'user' | 'org'

export interface BurndownPoint {
  date: string
  remaining: number
  ideal: number
}

export type BurndownUnit = 'points' | 'count'

export interface BurndownResponse {
  iteration_id: number
  start_date: string
  end_date: string
  total: number
  /** 实际生效单位（请求 points 但数据全无点数时会自动回退为 count） */
  unit: BurndownUnit
  points: BurndownPoint[]
}

export interface VelocityPoint {
  iteration_id: number
  name: string
  start_date: string
  end_date: string
  committed_points: number
  completed_points: number
}

export interface VelocityResponse {
  points: VelocityPoint[]
  average_velocity: number
}

export interface BugTrendPoint {
  date: string
  created: number
  resolved: number
}

export interface BugTrendResponse {
  points: BugTrendPoint[]
}

export async function fetchOverview() {
  const { data } = await client.get<OverviewResponse>('/dashboard/overview')
  return data
}

export async function fetchGantt(params: {
  scope: GanttScope
  id?: number
  iteration_id?: number
}) {
  const { data } = await client.get<GanttResponse>('/dashboard/gantt', { params })
  return data
}

export async function fetchBurndown(iterationId: number, unit: BurndownUnit = 'points') {
  const { data } = await client.get<BurndownResponse>('/dashboard/burndown', {
    params: { iteration_id: iterationId, unit },
  })
  return data
}

export async function fetchBugTrend(projectId: number, days = 30) {
  const { data } = await client.get<BugTrendResponse>('/dashboard/bug-trend', {
    params: { project_id: projectId, days },
  })
  return data
}

export async function fetchVelocity(projectId: number, limit = 6) {
  const { data } = await client.get<VelocityResponse>('/dashboard/velocity', {
    params: { project_id: projectId, limit },
  })
  return data
}
