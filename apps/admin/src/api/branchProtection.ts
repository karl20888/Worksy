import client from './client'

export interface BranchProtectionRule {
  id: number
  org_id: number
  repo_id: number
  branch: string
  require_pr: boolean
  no_force_push: boolean
  no_delete: boolean
  required_approvals: number
  created_at: string
  updated_at: string
}

export interface PutRulePayload {
  branch: string
  require_pr?: boolean
  no_force_push?: boolean
  no_delete?: boolean
  required_approvals?: number
}

/** 列出仓库的分支保护规则（成员可读） */
export async function listProtectionRules(repoId: number): Promise<BranchProtectionRule[]> {
  const { data } = await client.get<BranchProtectionRule[]>(`/repos/${repoId}/protection`)
  return data
}

/** upsert 一条规则（按 repo+branch，owner/pm） */
export async function putProtectionRule(
  repoId: number,
  payload: PutRulePayload,
): Promise<BranchProtectionRule> {
  const { data } = await client.put<BranchProtectionRule>(`/repos/${repoId}/protection`, payload)
  return data
}

/** 删除一条规则 */
export async function deleteProtectionRule(repoId: number, ruleId: number): Promise<void> {
  await client.delete(`/repos/${repoId}/protection/${ruleId}`)
}
