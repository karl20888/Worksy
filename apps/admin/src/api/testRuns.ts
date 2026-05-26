import client from './client'

export type RunResult = 'pass' | 'fail' | 'blocked' | 'skip'

export interface TestRun {
  id: number
  project_id: number
  test_case_id: number
  iteration_id: number | null
  result: RunResult
  runner_id: number
  executed_at: string
  duration_ms: number | null
  note: string | null
  bug_id: number | null
  created_at: string
}

export const RUN_RESULT_META: Record<RunResult, { label: string; color: string }> = {
  pass: { label: '通过', color: 'bg-emerald-200 text-emerald-800' },
  fail: { label: '失败', color: 'bg-rose-200 text-rose-800' },
  blocked: { label: '阻塞', color: 'bg-amber-200 text-amber-800' },
  skip: { label: '跳过', color: 'bg-zinc-200 text-zinc-700' },
}

export async function createTestRun(
  tcId: number,
  payload: { result: RunResult; note?: string; iteration_id?: number; duration_ms?: number },
): Promise<TestRun> {
  const { data } = await client.post<TestRun>(`/test-cases/${tcId}/runs`, payload)
  return data
}

export async function listTestCaseRuns(tcId: number): Promise<TestRun[]> {
  const { data } = await client.get<TestRun[]>(`/test-cases/${tcId}/runs`)
  return data
}

export async function listProjectTestRuns(
  projectId: number,
  query: { iteration_id?: number; result?: RunResult; runner?: number } = {},
): Promise<TestRun[]> {
  const { data } = await client.get<TestRun[]>(`/projects/${projectId}/test-runs`, { params: query })
  return data
}

export async function updateTestRun(
  runId: number,
  payload: { result?: RunResult; note?: string | null },
): Promise<TestRun> {
  const { data } = await client.patch<TestRun>(`/test-runs/${runId}`, payload)
  return data
}

export async function createBugFromRun(
  runId: number,
  payload: { title?: string; severity?: string; environment?: string; affected_version?: string } = {},
): Promise<{ bug_id: number; bug_key: string; run_id: number }> {
  const { data } = await client.post(`/test-runs/${runId}/create-bug`, payload)
  return data
}
