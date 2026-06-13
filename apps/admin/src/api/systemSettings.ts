import client from './client'

/** AI 限流配置键：每用户每分钟最多 N 次（起草+拆解合计），0 = 不限流 */
export const KEY_AI_RATE_LIMIT = 'ai_rate_limit_per_minute'

/** 注册开关：false 时 /auth/register 拒绝新注册（超管仍可在用户管理拉人），缺省 true */
export const KEY_REGISTRATION_ENABLED = 'registration_enabled'

/** 全部系统参数（super_admin）；未设置过的 key 不出现 */
export async function getSystemSettings(): Promise<Record<string, unknown>> {
  return (await client.get<Record<string, unknown>>('/system-settings')).data
}

/** 单 key upsert（super_admin，key 走后端白名单） */
export async function putSystemSetting(key: string, value: unknown): Promise<void> {
  await client.put('/system-settings', { key, value })
}
