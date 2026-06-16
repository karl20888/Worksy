// 引用 chip 的 icon / 配色集中映射，供 ReferencePicker / CommentBody / NodeView 共用。
import {
  Bookmark,
  Bug,
  FileCode,
  FileText,
  ListChecks,
  Palette,
  Shapes,
  type LucideIcon,
} from 'lucide-vue-next'

export interface ChipVisual {
  icon: LucideIcon
  color: string
  bg: string
}

const WORK_ITEM_VISUAL: Record<string, ChipVisual> = {
  story: { icon: Bookmark, color: '#67c23a', bg: 'rgba(103,194,58,.12)' },
  task: { icon: ListChecks, color: '#409eff', bg: 'rgba(64,158,255,.12)' },
  bug: { icon: Bug, color: '#f56c6c', bg: 'rgba(245,108,108,.12)' },
}

const TYPE_VISUAL: Record<string, ChipVisual> = {
  document: { icon: FileText, color: '#8957e5', bg: 'rgba(137,87,229,.12)' },
  drawing: { icon: Shapes, color: '#e8590c', bg: 'rgba(232,89,12,.12)' },
  design: { icon: Palette, color: '#1098ad', bg: 'rgba(16,152,173,.12)' },
  repo_file: { icon: FileCode, color: '#5c6370', bg: 'rgba(92,99,112,.14)' },
}

const FALLBACK: ChipVisual = { icon: FileText, color: '#6b7280', bg: 'rgba(107,114,128,.12)' }

/** type(+work_item 的 itemType) → 视觉 */
export function chipVisual(type: string | null | undefined, itemType?: string | null): ChipVisual {
  if (type === 'work_item') {
    return WORK_ITEM_VISUAL[itemType ?? 'story'] ?? WORK_ITEM_VISUAL.story
  }
  return TYPE_VISUAL[type ?? ''] ?? FALLBACK
}

/** 分组标题 */
export const GROUP_META: Record<string, string> = {
  user: '成员',
  work_item: '需求 · 任务 · Bug',
  document: '文档',
  drawing: '画板',
  design: '设计',
  repo_file: '代码文件',
}
