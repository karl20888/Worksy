// 统一 @ 引用搜索的共享逻辑：query→items（防抖）+ 按类型分组 + 键盘游标。
// 无 DOM 依赖，被 Tiptap suggestion 弹层与评论 textarea 下拉复用。
import { computed, ref } from 'vue'
import { mentionSearch, type MentionItem } from '@/api/references'
import { GROUP_META } from '@/components/rich/refVisual'

export interface MentionGroup {
  key: string
  title: string
  items: MentionItem[]
}

const GROUP_ORDER = ['user', 'work_item', 'document', 'drawing', 'design', 'repo_file'] as const

/** 每个候选项的稳定 uid（含 label 以区分同仓不同文件的 repo_file） */
export function itemUid(i: MentionItem): string {
  return `${i.kind}:${i.type ?? 'user'}:${i.id}:${i.label}`
}

/** 把扁平候选按类型分组（供 composable 与 Tiptap 弹层复用） */
export function groupMentionItems(items: MentionItem[]): MentionGroup[] {
  return GROUP_ORDER.map((k) => ({
    key: k,
    title: GROUP_META[k] ?? k,
    items: items.filter((i) => (i.kind === 'user' ? 'user' : i.type) === k),
  })).filter((g) => g.items.length > 0)
}

/** '@doc:登录' / 'bug:' / '登录' → { q, types } */
export function parseTypePrefix(raw: string): { q: string; types?: string[] } {
  const m = /^([a-zA-Z]+):(.*)$/.exec(raw)
  if (!m) return { q: raw }
  const map: Record<string, string> = {
    doc: 'document',
    document: 'document',
    wi: 'work_item',
    story: 'work_item',
    task: 'work_item',
    bug: 'work_item',
    drw: 'drawing',
    drawing: 'drawing',
    dsn: 'design',
    design: 'design',
    file: 'repo_file',
    code: 'repo_file',
    user: 'user',
    member: 'user',
  }
  const t = map[m[1].toLowerCase()]
  return t ? { q: m[2], types: [t] } : { q: raw }
}

export function useMentionSuggest() {
  const items = ref<MentionItem[]>([])
  const loading = ref(false)
  const cursor = ref(0)
  let seq = 0
  let timer: ReturnType<typeof setTimeout> | null = null

  const groups = computed<MentionGroup[]>(() => groupMentionItems(items.value))

  // 展示顺序拍平（与分组渲染顺序一致），键盘游标基于它
  const flat = computed<MentionItem[]>(() => groups.value.flatMap((g) => g.items))
  const active = computed<MentionItem | null>(() => flat.value[cursor.value] ?? null)
  const activeUid = computed(() => (active.value ? itemUid(active.value) : ''))

  async function query(projectId: number, raw: string) {
    const { q, types } = parseTypePrefix(raw)
    const mine = ++seq
    loading.value = true
    try {
      const res = await mentionSearch(projectId, q, types)
      if (mine !== seq) return // 过期响应丢弃
      items.value = res
      cursor.value = 0
    } catch {
      if (mine === seq) items.value = []
    } finally {
      if (mine === seq) loading.value = false
    }
  }

  /** 防抖触发搜索（180ms） */
  function run(projectId: number, raw: string) {
    if (timer) clearTimeout(timer)
    timer = setTimeout(() => query(projectId, raw), 180)
  }

  function move(delta: number) {
    const n = flat.value.length
    if (n === 0) return
    cursor.value = (cursor.value + delta + n) % n
  }

  /** 鼠标悬停：把游标移到该项 */
  function hover(item: MentionItem) {
    const idx = flat.value.findIndex((f) => itemUid(f) === itemUid(item))
    if (idx >= 0) cursor.value = idx
  }

  function reset() {
    if (timer) clearTimeout(timer)
    seq++
    items.value = []
    cursor.value = 0
    loading.value = false
  }

  return { items, loading, cursor, groups, flat, active, activeUid, run, query, move, hover, reset }
}
