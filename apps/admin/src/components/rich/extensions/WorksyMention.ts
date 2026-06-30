import { Node, mergeAttributes } from '@tiptap/core'
import { VueNodeViewRenderer } from '@tiptap/vue-3'
import Suggestion from '@tiptap/suggestion'
import { Plugin, PluginKey } from '@tiptap/pm/state'
import { Node as PMNode } from '@tiptap/pm/model'
import MentionChipNodeView from '../MentionChipNodeView.vue'
import { buildMentionSuggestion } from './mentionSuggestion'
import { parseWorksyHref } from '@/api/references'

/**
 * 统一 @ 引用的 Tiptap 原子节点。
 * - 编辑器内渲染为 Vue chip（MentionChipNodeView）
 * - 序列化为 Markdown 链接 `[label](worksy:type:id)`（user → `@username`）
 * - 加载时由 appendTransaction 把 markdown 解析出的 `worksy:` 链接升格成本节点
 */
export const WorksyMention = Node.create({
  name: 'worksyMention',
  group: 'inline',
  inline: true,
  atom: true,
  selectable: true,
  draggable: false,

  addAttributes() {
    return {
      kind: { default: 'reference' }, // 'user' | 'reference'
      refType: { default: null },
      id: { default: '' },
      label: { default: '' },
      username: { default: null },
      token: { default: '' }, // 完整 worksy: token（reference 用）
    }
  },

  parseHTML() {
    return [
      {
        tag: 'a[data-worksy-mention]',
        getAttrs: (el) => {
          const e = el as HTMLElement
          return {
            kind: e.getAttribute('data-kind') || 'reference',
            refType: e.getAttribute('data-ref-type') || null,
            id: e.getAttribute('data-id') || '',
            label: (e.textContent || '').replace(/^@/, ''),
            username: e.getAttribute('data-username') || null,
            token: e.getAttribute('data-token') || '',
          }
        },
      },
    ]
  },

  renderHTML({ node, HTMLAttributes }) {
    const a = node.attrs
    const isUser = a.kind === 'user'
    const href = isUser ? `worksy:user:${a.id}` : a.token || ''
    const text = isUser ? `@${a.username ?? a.label}` : a.label
    return [
      'a',
      mergeAttributes(HTMLAttributes, {
        'data-worksy-mention': '',
        'data-kind': a.kind,
        'data-ref-type': a.refType ?? '',
        'data-id': a.id,
        'data-username': a.username ?? '',
        'data-token': a.token ?? '',
        href,
      }),
      text,
    ]
  },

  addNodeView() {
    return VueNodeViewRenderer(MentionChipNodeView)
  },

  // tiptap-markdown 序列化钩子
  addStorage() {
    return {
      markdown: {
        // eslint-disable-next-line @typescript-eslint/no-explicit-any -- tiptap-markdown 回调，state 为 MarkdownSerializerState（prosemirror-markdown 传递依赖无直接导出）
        serialize(state: any, node: any) {
          const a = node.attrs
          if (a.kind === 'user') {
            state.write(`@${a.username ?? a.label}`)
          } else {
            state.write(`[${a.label}](${a.token})`)
          }
        },
        parse: {},
      },
    }
  },

  addProseMirrorPlugins() {
    return [
      Suggestion({
        editor: this.editor,
        ...buildMentionSuggestion(),
      }),
      worksyLinkRewritePlugin(),
    ]
  },
})

/**
 * 把 markdown 解析出的「带 worksy: href 的 link mark 文本」升格成 worksyMention 原子节点。
 * 在每个事务后扫描；无 worksy 链接时 no-op（升格后不再有，故不会循环）。
 */
function worksyLinkRewritePlugin() {
  return new Plugin({
    key: new PluginKey('worksyMentionLinkRewrite'),
    appendTransaction: (_transactions, _oldState, newState) => {
      const linkType = newState.schema.marks.link
      const nodeType = newState.schema.nodes.worksyMention
      if (!linkType || !nodeType) return null
      const repl: { from: number; to: number; node: PMNode }[] = []
      newState.doc.descendants((node, pos) => {
        if (!node.isText || !node.text) return
        const link = node.marks.find((m) => m.type === linkType)
        const href = link?.attrs?.href as string | undefined
        if (typeof href !== 'string' || !href.startsWith('worksy:')) return
        const text = node.text
        let attrs: Record<string, unknown>
        if (href.startsWith('worksy:user:')) {
          const id = href.slice('worksy:user:'.length)
          attrs = {
            kind: 'user',
            refType: null,
            id,
            label: text,
            username: text.replace(/^@/, ''),
            token: href,
          }
        } else {
          const tok = parseWorksyHref(href)
          if (!tok) return
          attrs = {
            kind: 'reference',
            refType: tok.type,
            id: String(tok.id),
            label: text,
            username: null,
            token: href,
          }
        }
        repl.push({ from: pos, to: pos + node.nodeSize, node: nodeType.create(attrs) })
      })
      if (repl.length === 0) return null
      let tr = newState.tr
      for (let i = repl.length - 1; i >= 0; i--) {
        tr = tr.replaceWith(repl[i].from, repl[i].to, repl[i].node)
      }
      return tr
    },
  })
}

export default WorksyMention
