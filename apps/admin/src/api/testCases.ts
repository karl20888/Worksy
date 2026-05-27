import client from './client'

export type Priority = 'p0' | 'p1' | 'p2' | 'p3'

export type TestCaseStatus = 'active' | 'archived'

export interface TestStep {
  action: string
  expected: string
}

export interface TestCase {
  id: number
  project_id: number
  key: string
  title: string
  priority: Priority
  module: string | null
  preconditions: string | null
  steps: TestStep[]
  postconditions: string | null
  status: TestCaseStatus
  author_id: number
  created_at: string
  updated_at: string
}

export interface LinkedStory {
  work_item_id: number
  key: string
  title: string
  status: string
  assignee_id: number | null
  linked_by: number
  linked_at: string
}

export interface LinkedTestCase {
  test_case_id: number
  key: string
  title: string
  status: TestCaseStatus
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
    title: string
    priority?: Priority
    module?: string
    preconditions?: string
    steps?: TestStep[]
    postconditions?: string
  },
): Promise<TestCase> {
  const { data } = await client.post<TestCase>(`/projects/${projectId}/test-cases`, payload)
  return data
}

export async function updateTestCase(
  tcId: number,
  payload: Partial<{
    title: string
    priority: Priority
    module: string | null
    preconditions: string | null
    steps: TestStep[]
    postconditions: string | null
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

export async function listTestCaseLinks(tcId: number): Promise<LinkedStory[]> {
  const { data } = await client.get<LinkedStory[]>(`/test-cases/${tcId}/links`)
  return data
}

export async function addTestCaseLink(tcId: number, workItemId: number): Promise<void> {
  await client.post(`/test-cases/${tcId}/links`, { work_item_id: workItemId })
}

export async function removeTestCaseLink(tcId: number, wiId: number): Promise<void> {
  await client.delete(`/test-cases/${tcId}/links/${wiId}`)
}

export async function listWorkItemTestCases(wiId: number): Promise<LinkedTestCase[]> {
  const { data } = await client.get<LinkedTestCase[]>(`/work-items/${wiId}/test-cases`)
  return data
}
