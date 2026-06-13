import client from './client'

export interface LlmProvider {
  id: number
  name: string
  base_url: string
  /** key 打码提示（****+尾4位），key 本体永不回传 */
  api_key_hint: string
  protocol: 'openai' | 'anthropic'
  /** 默认模型：模型绑定时默认带出 */
  preferred_model: string | null
  is_active: boolean
  created_at: string
  updated_at: string
}
export interface ProviderInput {
  name: string
  base_url: string
  api_key?: string | null // create 必填；update 留空=保留旧 key
  protocol: 'openai' | 'anthropic'
  preferred_model?: string | null
  is_active: boolean
}
export interface ModelConfig {
  id: number
  task_type: string
  provider_id: number
  model_name: string
  temperature: number
  max_tokens: number | null
  is_active: boolean
}
export interface ModelInput {
  task_type: string
  provider_id: number
  model_name: string
  temperature: number
  max_tokens?: number | null
  is_active: boolean
}

export async function listProviders(): Promise<LlmProvider[]> {
  return (await client.get<LlmProvider[]>('/llm/providers')).data
}
export async function createProvider(input: ProviderInput): Promise<LlmProvider> {
  return (await client.post<LlmProvider>('/llm/providers', input)).data
}
export async function updateProvider(id: number, input: ProviderInput): Promise<LlmProvider> {
  return (await client.patch<LlmProvider>(`/llm/providers/${id}`, input)).data
}
export async function deleteProvider(id: number): Promise<void> {
  await client.delete(`/llm/providers/${id}`)
}
export async function listModels(): Promise<ModelConfig[]> {
  return (await client.get<ModelConfig[]>('/llm/models')).data
}
export async function createModel(input: ModelInput): Promise<ModelConfig> {
  return (await client.post<ModelConfig>('/llm/models', input)).data
}
export async function updateModel(id: number, input: ModelInput): Promise<ModelConfig> {
  return (await client.patch<ModelConfig>(`/llm/models/${id}`, input)).data
}
export async function deleteModel(id: number): Promise<void> {
  await client.delete(`/llm/models/${id}`)
}
/** 测试连接：免填模型，后端直接探供应商 /models 端点 */
export async function testProvider(id: number): Promise<{ ok: boolean; message?: string }> {
  return (await client.post(`/llm/providers/${id}/test`)).data
}
/** 拉取供应商可用模型列表（拉不到返回空数组，前端退化为手填） */
export async function getProviderModels(id: number): Promise<string[]> {
  const { data } = await client.get<{ models: string[] }>(`/llm/providers/${id}/models`)
  return data.models ?? []
}
