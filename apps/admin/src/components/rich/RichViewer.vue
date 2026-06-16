<script setup lang="ts">
import { onBeforeUnmount, watch } from 'vue'
import { useRouter } from 'vue-router'
import { useEditor, EditorContent } from '@tiptap/vue-3'
import StarterKit from '@tiptap/starter-kit'
import WorksyMention from './extensions/WorksyMention'
import { useProjectStore } from '@/stores/project'
import { parseWorksyHref, refToPath } from '@/api/references'
import Image from '@tiptap/extension-image'
import Typography from '@tiptap/extension-typography'
import TaskList from '@tiptap/extension-task-list'
import TaskItem from '@tiptap/extension-task-item'
import { Table } from '@tiptap/extension-table'
import TableRow from '@tiptap/extension-table-row'
import TableCell from '@tiptap/extension-table-cell'
import TableHeader from '@tiptap/extension-table-header'
import { Markdown } from 'tiptap-markdown'

const props = withDefaults(
  defineProps<{
    modelValue?: string
  }>(),
  { modelValue: '' },
)

const editor = useEditor({
  editable: false,
  content: props.modelValue,
  extensions: [
    StarterKit.configure({ heading: { levels: [1, 2, 3] }, link: { protocols: ['worksy'] } }),
    Image.configure({ inline: false, allowBase64: true }),
    Typography,
    TaskList,
    TaskItem.configure({ nested: true }),
    Table,
    TableRow,
    TableCell,
    TableHeader,
    Markdown.configure({ html: false, tightLists: true }),
    WorksyMention,
  ],
  editorProps: {
    attributes: { class: 'worksy-prose' },
  },
})

watch(
  () => props.modelValue,
  (val) => {
    const ed = editor.value
    if (!ed) return
    ed.commands.setContent(val ?? '', { emitUpdate: false })
  },
)

const router = useRouter()
const project = useProjectStore()
// 兜底：拦截任何未走 NodeView 的 worksy: 链接点击 → 走内部路由（绝不触发浏览器伪协议跳转）
function onViewerClick(e: MouseEvent) {
  const a = (e.target as HTMLElement).closest('a[href^="worksy:"]') as HTMLAnchorElement | null
  if (!a) return
  e.preventDefault()
  const tok = parseWorksyHref(a.getAttribute('href') || '')
  if (!tok) return
  const path = refToPath(tok, project.current?.id ?? 0)
  if (path) router.push(path)
}

onBeforeUnmount(() => {
  editor.value?.destroy()
})
</script>

<template>
  <div @click.capture="onViewerClick">
    <EditorContent v-if="editor" :editor="editor" />
  </div>
</template>
