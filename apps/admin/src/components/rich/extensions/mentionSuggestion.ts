import { VueRenderer } from '@tiptap/vue-3'
import type { SuggestionOptions, SuggestionProps, SuggestionKeyDownProps } from '@tiptap/suggestion'
import type { Editor, Range } from '@tiptap/core'
import { mentionSearch, type MentionItem } from '@/api/references'
import { parseTypePrefix } from '@/composables/useMentionSuggest'
import { useProjectStore } from '@/stores/project'
import MentionList from './MentionList.vue'

function positionPopup(el: HTMLElement, rect: DOMRect | null) {
  if (!rect) return
  el.style.position = 'fixed'
  el.style.top = `${rect.bottom + 4}px`
  el.style.left = `${rect.left}px`
  el.style.zIndex = '1000'
}

export function buildMentionSuggestion(): Omit<SuggestionOptions, 'editor'> {
  return {
    char: '@',
    allowSpaces: false,
    // 触发后查询：统一搜「人 + 内容」，支持 @doc: 类型前缀
    items: async ({ query }: { query: string }): Promise<MentionItem[]> => {
      const project = useProjectStore()
      if (!project.current) return []
      const { q, types } = parseTypePrefix(query)
      try {
        return await mentionSearch(project.current.id, q, types)
      } catch {
        return []
      }
    },
    // 选中候选 → 插入原子节点（user / reference 分叉）+ 尾随空格
    command: ({ editor, range, props }: { editor: Editor; range: Range; props: MentionItem }) => {
      const item = props
      const attrs =
        item.kind === 'user'
          ? {
              kind: 'user',
              refType: null,
              id: String(item.id),
              label: item.label,
              username: item.username,
              token: `worksy:user:${item.id}`,
            }
          : {
              kind: 'reference',
              refType: item.type,
              id: String(item.id),
              label: item.label,
              username: null,
              token: item.token,
            }
      editor
        .chain()
        .focus()
        .insertContentAt(range, [
          { type: 'worksyMention', attrs },
          { type: 'text', text: ' ' },
        ])
        .run()
    },
    render: () => {
      let renderer: VueRenderer | null = null
      let popup: HTMLElement | null = null
      let getRect: (() => DOMRect | null) | null = null
      // 实时按光标重定位（onStart 存的 clientRect 是 live 函数，滚动后返回新视口坐标）
      const reposition = () => {
        if (popup) positionPopup(popup, getRect?.() ?? null)
      }

      return {
        onStart: (props: SuggestionProps<MentionItem>) => {
          getRect = props.clientRect ?? null
          renderer = new VueRenderer(MentionList, {
            props: { items: props.items, command: props.command },
            editor: props.editor,
          })
          popup = document.createElement('div')
          popup.appendChild(renderer.element as HTMLElement)
          document.body.appendChild(popup)
          reposition()
          // 跟随外层任意祖先滚动 + 窗口缩放重定位（capture 捕获所有滚动容器的 scroll）
          window.addEventListener('scroll', reposition, true)
          window.addEventListener('resize', reposition)
        },
        onUpdate: (props: SuggestionProps<MentionItem>) => {
          getRect = props.clientRect ?? null
          renderer?.updateProps({ items: props.items, command: props.command })
          reposition()
        },
        onKeyDown: (props: SuggestionKeyDownProps): boolean => {
          if (props.event.key === 'Escape') {
            popup?.remove()
            return true
          }
          const ref = renderer?.ref as { onKeyDown?: (e: KeyboardEvent) => boolean } | undefined
          return ref?.onKeyDown?.(props.event) ?? false
        },
        onExit: () => {
          window.removeEventListener('scroll', reposition, true)
          window.removeEventListener('resize', reposition)
          popup?.remove()
          popup = null
          renderer?.destroy()
          renderer = null
          getRect = null
        },
      }
    },
  }
}
