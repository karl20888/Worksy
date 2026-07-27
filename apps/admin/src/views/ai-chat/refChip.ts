// AI 聊天的业务引用小类型：把 mention 候选压成"发给后端的 token + 展示用的标签"。
// 单独成模块而不是塞进 .vue，是因为组合器（ChatView）与气泡（MessageBubble）都要用它，
// 而气泡那边只读、不该被迫依赖编辑态组件。
import type { MentionItem, RefType } from '@/api/references'

/** 一枚业务引用：token 即后端契约里的 `type:id`（如 `work_item:12`） */
export interface ChatRefChip {
  token: string
  label: string
  type: RefType
  itemType: string | null
}

/**
 * `type:id` → 兜底 chip。
 * 引用的实体可能已被删除、或解析接口挂了，这时仍要把"当时喂过一个东西"显示出来，
 * 直接不渲染会让历史消息看起来从没带过引用。
 */
export function fallbackChip(token: string): ChatRefChip | null {
  const colon = token.indexOf(':')
  if (colon <= 0) return null
  const type = token.slice(0, colon) as RefType
  const id = token.slice(colon + 1)
  return { token, label: `${type} #${id}`, type, itemType: null }
}

/** mention 候选 → chip；人（kind=user）不是可喂给 AI 的实体，直接丢弃 */
export function toChip(item: MentionItem): ChatRefChip | null {
  if (item.kind !== 'reference' || !item.type) return null
  return {
    token: `${item.type}:${item.id}`,
    label: item.label,
    type: item.type,
    itemType: item.item_type,
  }
}
