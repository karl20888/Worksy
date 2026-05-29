import client from './client'
import type { ReviewStatus, WorkItem } from './workItems'

export type Priority = 'p0' | 'p1' | 'p2' | 'p3'

export type TestCaseStatus = 'active' | 'archived'

export interface TestStep {
  action: string
  expected: string
}

export interface TestCase {
  id: number
  project_id: number
  story_id: number
  key: string
  title: string
  priority: Priority
  module: string | null
  preconditions: string | null
  steps: TestStep[]
  postconditions: string | null
  status: TestCaseStatus
  review_status: ReviewStatus | null
  author_id: number
  created_at: string
  updated_at: string
}

export const TEST_CASE_STATUS_META: Record<TestCaseStatus, { label: string; color: string }> = {
  active: { label: '活跃', color: 'bg-emerald-200 text-emerald-800' },
  archived: { label: '已归档', color: 'bg-zinc-200 text-zinc-700' },
}

export async function listTestCases(
  projectId: number,
  query: { status?: TestCaseStatus; priority?: Priority; module?: string; q?: string } = {},
): Promise<TestCase[]> {
  const { data } = await client.get<TestCase[]>(`/projects/${projectId}/test-cases`, { params: query })
  return data
}

export async function getTestCase(tcId: number): Promise<TestCase> {
  const { data } = await client.get<TestCase>(`/test-cases/${tcId}`)
  return data
}

export async function createTestCase(
  projectId: number,
  payload: {
    story_id: number
    title: string
    priority: Priority
    module?: string | null
    preconditions?: string | null
    steps: TestStep[]
    postconditions?: string | null
  },
): Promise<TestCase> {
  const { data } = await client.post<TestCase>(`/projects/${projectId}/test-cases`, payload)
  return data
}

export async function updateTestCase(
  tcId: number,
  payload: Partial<{
    story_id: number
    title: string
    priority: Priority
    module: string | null
    preconditions: string | null
    steps: TestStep[]
    postconditions: string | null
    status: TestCaseStatus
  }>,
): Promise<TestCase> {
  const { data } = await client.patch<TestCase>(`/test-cases/${tcId}`, payload)
  return data
}

export async function deleteTestCase(tcId: number): Promise<void> {
  await client.delete(`/test-cases/${tcId}`)
}

export async function archiveTestCase(tcId: number): Promise<TestCase> {
  const { data } = await client.post<TestCase>(`/test-cases/${tcId}/archive`)
  return data
}

export async function reactivateTestCase(tcId: number): Promise<TestCase> {
  const { data } = await client.post<TestCase>(`/test-cases/${tcId}/reactivate`)
  return data
}

export async function submitReview(tcId: number): Promise<{ review_status: ReviewStatus }> {
  const { data } = await client.post<{ review_status: ReviewStatus }>(`/test-cases/${tcId}/review/submit`)
  return data
}

export async function approveReview(tcId: number): Promise<{ review_status: ReviewStatus }> {
  const { data } = await client.post<{ review_status: ReviewStatus }>(`/test-cases/${tcId}/review/approve`)
  return data
}

export async function listTestCaseBugs(tcId: number): Promise<WorkItem[]> {
  const { data } = await client.get<WorkItem[]>(`/test-cases/${tcId}/bugs`)
  return data
}
