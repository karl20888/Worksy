// OpenPencil 设计 AI 配置注入到「与 admin 同源共享的 localStorage」的 key 契约 + 清理工具。
// 注入侧（DesignDetail.vue）与清理侧（登出 / 401 拦截）共用同一组 key 常量，避免两处漂移。
// 零依赖模块，避免与 api/client.ts 形成循环导入。
export const OP_AI_PREFIX = 'open-pencil:'
export const OP_AI_PROVIDERS = ['openai-compatible', 'anthropic-compatible'] as const

/**
 * 清掉注入的设计 AI 配置与凭据（把 Worksy JWT 当 apiKey 写进了 `ai-key:<provider>`）。
 * 在登出 / 401 / 每次重注前调用，避免 token 残留成孤儿、以及 provider 切换后旧 key 残留。
 */
export function clearDesignAiSeed(): void {
  const keys = [
    `${OP_AI_PREFIX}ai-provider`,
    `${OP_AI_PREFIX}ai-base-url`,
    `${OP_AI_PREFIX}ai-custom-model`,
    `${OP_AI_PREFIX}ai-api-type`,
    ...OP_AI_PROVIDERS.map((p) => `${OP_AI_PREFIX}ai-key:${p}`),
  ]
  keys.forEach((k) => localStorage.removeItem(k))
}
