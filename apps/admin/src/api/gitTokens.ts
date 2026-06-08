import client from './client'

export interface GitToken {
  id: number
  name: string
  token_prefix: string
  last_used_at: string | null
  expires_at: string | null
  created_at: string
}

export interface CreatedGitToken extends GitToken {
  plaintext: string
}

export async function listGitTokens(): Promise<GitToken[]> {
  const { data } = await client.get<GitToken[]>('/git-tokens')
  return data
}

export async function createGitToken(name: string, expiresAt?: string): Promise<CreatedGitToken> {
  const { data } = await client.post<CreatedGitToken>('/git-tokens', {
    name,
    expires_at: expiresAt ?? null,
  })
  return data
}

export async function deleteGitToken(id: number): Promise<void> {
  await client.delete(`/git-tokens/${id}`)
}
