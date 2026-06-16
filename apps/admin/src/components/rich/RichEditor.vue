<script setup lang="ts">
import { onBeforeUnmount, watch } from 'vue'
import { useEditor, EditorContent, type Editor } from '@tiptap/vue-3'
import StarterKit from '@tiptap/starter-kit'
import WorksyMention from './extensions/WorksyMention'
import Image from '@tiptap/extension-image'
import Placeholder from '@tiptap/extension-placeholder'
import Typography from '@tiptap/extension-typography'
import TaskList from '@tiptap/extension-task-list'
import TaskItem from '@tiptap/extension-task-item'
import { Table } from '@tiptap/extension-table'
import TableRow from '@tiptap/extension-table-row'
import TableCell from '@tiptap/extension-table-cell'
import TableHeader from '@tiptap/extension-table-header'
import { Markdown } from 'tiptap-markdown'
import {
  Bold, Italic, Strikethrough, Underline as UnderlineIcon, Code as CodeIcon,
  Heading1, Heading2, Heading3, List, ListOrdered, ListChecks,
  Quote, Link as LinkIcon, Image as ImageIcon, Minus, Undo2, Redo2,
  Table as TableIcon, Code2,
} from 'lucide-vue-next'
import { promptDialog, toast } from '@/ui'
import { uploadInlineImage } from '@/api/uploads'

const props = withDefaults(
  defineProps<{
    modelValue?: string
    placeholder?: string
    minHeight?: string
  }>(),
  { modelValue: '', placeholder: '在这里写点什么…', minHeight: '180px' },
)

const emit = defineEmits<{
  (e: 'update:modelValue', v: string): void
}>()

function getMarkdownFrom(ed: { storage: unknown }): string {
  const storage = ed.storage as { markdown?: { getMarkdown(): string } }
  return storage.markdown?.getMarkdown() ?? ''
}

function pickImageFiles(items: FileList | undefined | null): File[] {
  if (!items || items.length === 0) return []
  return Array.from(items).filter((f) => f.type.startsWith('image/'))
}

async function uploadAndInsert(file: File) {
  try {
    const { url } = await uploadInlineImage(file)
    editor.value?.chain().focus().setImage({ src: url, alt: file.name }).run()
  } catch (e) {
    const msg =
      (e as { response?: { data?: { message?: string } } })?.response?.data?.message
    toast.error(msg ?? `图片「${file.name}」上传失败`)
  }
}

const editor = useEditor({
  content: props.modelValue,
  extensions: [
    StarterKit.configure({
      heading: { levels: [1, 2, 3] },
      link: { protocols: ['worksy'], openOnClick: false },
    }),
    Image.configure({ inline: false, allowBase64: true }),
    Placeholder.configure({ placeholder: props.placeholder }),
    Typography,
    TaskList,
    TaskItem.configure({ nested: true }),
    Table.configure({ resizable: true }),
    TableRow,
    TableCell,
    TableHeader,
    Markdown.configure({
      html: false,
      tightLists: true,
      transformPastedText: true,
      transformCopiedText: true,
    }),
    WorksyMention,
  ],
  editorProps: {
    attributes: {
      class: 'worksy-prose focus:outline-none',
    },
    handlePaste: (_view, event) => {
      const files = pickImageFiles(event.clipboardData?.files)
      if (files.length === 0) return false
      event.preventDefault()
      files.forEach(uploadAndInsert)
      return true
    },
    handleDrop: (_view, event, _slice, moved) => {
      if (moved) return false
      const dt = event.dataTransfer
      const files = pickImageFiles(dt?.files)
      if (files.length === 0) return false
      event.preventDefault()
      files.forEach(uploadAndInsert)
      return true
    },
  },
  onUpdate: ({ editor }) => {
    const md = getMarkdownFrom(editor)
    emit('update:modelValue', md)
  },
})

watch(
  () => props.modelValue,
  (val) => {
    const ed = editor.value
    if (!ed) return
    const current = getMarkdownFrom(ed)
    if ((val ?? '') === current) return
    ed.commands.setContent(val ?? '', { emitUpdate: false })
  },
)

onBeforeUnmount(() => {
  editor.value?.destroy()
})

function withEditor(fn: (ed: Editor) => void) {
  const ed = editor.value
  if (!ed) return
  fn(ed)
}

async function setLink() {
  const ed = editor.value
  if (!ed) return
  const previous = (ed.getAttributes('link').href as string | undefined) ?? ''
  const url = await promptDialog({
    title: '插入链接',
    message: '留空可移除当前链接',
    placeholder: 'https://example.com',
    defaultValue: previous,
  })
  if (url === null) return
  const chain = ed.chain().focus().extendMarkRange('link')
  if (url.trim() === '') chain.unsetLink().run()
  else chain.setLink({ href: url.trim() }).run()
}

function addImage() {
  const input = document.createElement('input')
  input.type = 'file'
  input.accept = 'image/*'
  input.multiple = true
  input.style.display = 'none'
  input.addEventListener('change', () => {
    const files = Array.from(input.files ?? [])
    files.forEach(uploadAndInsert)
    input.remove()
  })
  document.body.appendChild(input)
  input.click()
}

function addTable() {
  editor.value
    ?.chain()
    .focus()
    .insertTable({ rows: 3, cols: 3, withHeaderRow: true })
    .run()
}

interface ToolDef {
  key: string
  label: string
  icon: typeof Bold
  action: (ed: Editor) => void
  isActive?: (ed: Editor) => boolean
  disabled?: (ed: Editor) => boolean
}

const TOOLS: ToolDef[][] = [
  [
    {
      key: 'undo',
      label: '撤销',
      icon: Undo2,
      action: (ed) => ed.chain().focus().undo().run(),
      disabled: (ed) => !ed.can().undo(),
    },
    {
      key: 'redo',
      label: '重做',
      icon: Redo2,
      action: (ed) => ed.chain().focus().redo().run(),
      disabled: (ed) => !ed.can().redo(),
    },
  ],
  [
    {
      key: 'h1',
      label: '一级标题',
      icon: Heading1,
      action: (ed) => ed.chain().focus().toggleHeading({ level: 1 }).run(),
      isActive: (ed) => ed.isActive('heading', { level: 1 }),
    },
    {
      key: 'h2',
      label: '二级标题',
      icon: Heading2,
      action: (ed) => ed.chain().focus().toggleHeading({ level: 2 }).run(),
      isActive: (ed) => ed.isActive('heading', { level: 2 }),
    },
    {
      key: 'h3',
      label: '三级标题',
      icon: Heading3,
      action: (ed) => ed.chain().focus().toggleHeading({ level: 3 }).run(),
      isActive: (ed) => ed.isActive('heading', { level: 3 }),
    },
  ],
  [
    {
      key: 'bold',
      label: '加粗',
      icon: Bold,
      action: (ed) => ed.chain().focus().toggleBold().run(),
      isActive: (ed) => ed.isActive('bold'),
    },
    {
      key: 'italic',
      label: '斜体',
      icon: Italic,
      action: (ed) => ed.chain().focus().toggleItalic().run(),
      isActive: (ed) => ed.isActive('italic'),
    },
    {
      key: 'underline',
      label: '下划线',
      icon: UnderlineIcon,
      action: (ed) => ed.chain().focus().toggleUnderline().run(),
      isActive: (ed) => ed.isActive('underline'),
    },
    {
      key: 'strike',
      label: '删除线',
      icon: Strikethrough,
      action: (ed) => ed.chain().focus().toggleStrike().run(),
      isActive: (ed) => ed.isActive('strike'),
    },
    {
      key: 'code',
      label: '行内代码',
      icon: CodeIcon,
      action: (ed) => ed.chain().focus().toggleCode().run(),
      isActive: (ed) => ed.isActive('code'),
    },
  ],
  [
    {
      key: 'bullet',
      label: '无序列表',
      icon: List,
      action: (ed) => ed.chain().focus().toggleBulletList().run(),
      isActive: (ed) => ed.isActive('bulletList'),
    },
    {
      key: 'ordered',
      label: '有序列表',
      icon: ListOrdered,
      action: (ed) => ed.chain().focus().toggleOrderedList().run(),
      isActive: (ed) => ed.isActive('orderedList'),
    },
    {
      key: 'task',
      label: '任务列表',
      icon: ListChecks,
      action: (ed) => ed.chain().focus().toggleTaskList().run(),
      isActive: (ed) => ed.isActive('taskList'),
    },
    {
      key: 'blockquote',
      label: '引用',
      icon: Quote,
      action: (ed) => ed.chain().focus().toggleBlockquote().run(),
      isActive: (ed) => ed.isActive('blockquote'),
    },
    {
      key: 'codeblock',
      label: '代码块',
      icon: Code2,
      action: (ed) => ed.chain().focus().toggleCodeBlock().run(),
      isActive: (ed) => ed.isActive('codeBlock'),
    },
  ],
  [
    {
      key: 'link',
      label: '链接',
      icon: LinkIcon,
      action: () => setLink(),
      isActive: (ed) => ed.isActive('link'),
    },
    {
      key: 'image',
      label: '上传图片（也可直接拖入 / 粘贴）',
      icon: ImageIcon,
      action: () => addImage(),
    },
    {
      key: 'table',
      label: '表格',
      icon: TableIcon,
      action: () => addTable(),
    },
    {
      key: 'hr',
      label: '分割线',
      icon: Minus,
      action: (ed) => ed.chain().focus().setHorizontalRule().run(),
    },
  ],
]
</script>

<template>
  <div
    v-if="editor"
    class="worksy-rich-editor flex flex-col rounded-md border border-[var(--color-border)]
           bg-[var(--color-surface)] overflow-hidden focus-within:border-[var(--color-primary)]
           focus-within:ring-2 focus-within:ring-[var(--color-primary)]/20 transition-all"
  >
    <div
      class="flex flex-wrap items-center gap-x-1 gap-y-1 px-2 py-1.5 border-b border-[var(--color-border)]
             bg-[var(--color-surface-soft)]"
    >
      <template v-for="(group, gi) in TOOLS" :key="gi">
        <div v-if="gi > 0" class="w-px h-5 bg-[var(--color-border)] mx-0.5" />
        <button
          v-for="t in group"
          :key="t.key"
          type="button"
          :title="t.label"
          :disabled="t.disabled ? t.disabled(editor) : false"
          class="inline-flex items-center justify-center w-7 h-7 rounded text-[var(--color-text-soft)]
                 hover:bg-[var(--color-primary-soft)] hover:text-[var(--color-primary)]
                 disabled:opacity-40 disabled:cursor-not-allowed disabled:hover:bg-transparent
                 disabled:hover:text-[var(--color-text-soft)] transition-colors cursor-pointer"
          :class="t.isActive && t.isActive(editor)
            ? 'bg-[var(--color-primary-soft)] text-[var(--color-primary)]'
            : ''"
          @click="withEditor(t.action)"
        >
          <component :is="t.icon" :size="14" />
        </button>
      </template>
    </div>

    <EditorContent
      :editor="editor"
      class="flex-1 flex flex-col overflow-auto px-4 py-3 cursor-text"
      :style="{ minHeight }"
    />
  </div>
</template>

<style>
/* Tiptap 编辑区域：与 Worksy 主题变量对齐，自动跟随暗色 */
.worksy-prose {
  color: var(--color-text);
  font-size: 14px;
  line-height: 1.7;
  word-break: break-word;
  /* 撑满 EditorContent 容器，让空白区域也能点击聚焦 */
  flex: 1;
  min-height: 100%;
}
.worksy-prose:focus { outline: none; }
.worksy-prose > * + * { margin-top: 0.75em; }

.worksy-prose h1 { font-size: 1.6em; font-weight: 700; margin-top: 0.6em; line-height: 1.3; }
.worksy-prose h2 { font-size: 1.35em; font-weight: 700; margin-top: 0.6em; line-height: 1.35; }
.worksy-prose h3 { font-size: 1.15em; font-weight: 600; margin-top: 0.6em; line-height: 1.4; }

.worksy-prose p { margin: 0; }
.worksy-prose strong { font-weight: 600; color: var(--color-text); }
.worksy-prose em { font-style: italic; }
.worksy-prose u { text-decoration: underline; }
.worksy-prose s { text-decoration: line-through; color: var(--color-text-muted); }

.worksy-prose a {
  color: var(--color-primary);
  text-decoration: underline;
  text-decoration-color: color-mix(in srgb, var(--color-primary) 40%, transparent);
  text-underline-offset: 2px;
}
.worksy-prose a:hover { color: var(--color-primary-strong); }

.worksy-prose code {
  font-family: var(--font-mono);
  font-size: 0.9em;
  background: var(--color-surface-soft);
  border: 1px solid var(--color-border);
  padding: 0.1em 0.4em;
  border-radius: 4px;
}
.worksy-prose pre {
  font-family: var(--font-mono);
  font-size: 0.9em;
  background: var(--color-surface-soft);
  border: 1px solid var(--color-border);
  border-radius: 8px;
  padding: 12px 14px;
  overflow-x: auto;
  color: var(--color-text);
}
.worksy-prose pre code {
  background: transparent;
  border: none;
  padding: 0;
  font-size: inherit;
}

.worksy-prose blockquote {
  border-left: 3px solid var(--color-primary);
  padding: 0.2em 0 0.2em 1em;
  color: var(--color-text-soft);
  background: color-mix(in srgb, var(--color-primary) 5%, transparent);
  border-radius: 0 6px 6px 0;
}

.worksy-prose ul,
.worksy-prose ol {
  padding-left: 1.5em;
}
.worksy-prose ul { list-style: disc; }
.worksy-prose ol { list-style: decimal; }
.worksy-prose li { margin: 0.15em 0; }
.worksy-prose li > p { margin: 0; }

.worksy-prose ul[data-type='taskList'] {
  list-style: none;
  padding-left: 0.25em;
}
.worksy-prose ul[data-type='taskList'] li {
  display: flex;
  align-items: flex-start;
  gap: 0.5em;
}
.worksy-prose ul[data-type='taskList'] li > label {
  flex-shrink: 0;
  margin-top: 0.25em;
}
.worksy-prose ul[data-type='taskList'] li > div { flex: 1; }
.worksy-prose ul[data-type='taskList'] li[data-checked='true'] > div {
  color: var(--color-text-muted);
  text-decoration: line-through;
}
.worksy-prose ul[data-type='taskList'] input[type='checkbox'] {
  width: 14px;
  height: 14px;
  accent-color: var(--color-primary);
  cursor: pointer;
}

.worksy-prose hr {
  border: none;
  border-top: 1px solid var(--color-border);
  margin: 1.2em 0;
}

.worksy-prose img {
  max-width: 100%;
  height: auto;
  border-radius: 6px;
  border: 1px solid var(--color-border);
}

.worksy-prose table {
  width: 100%;
  border-collapse: collapse;
  margin: 0.5em 0;
  table-layout: fixed;
  overflow: hidden;
}
.worksy-prose table td,
.worksy-prose table th {
  border: 1px solid var(--color-border);
  padding: 6px 10px;
  vertical-align: top;
  position: relative;
}
.worksy-prose table th {
  background: var(--color-surface-soft);
  font-weight: 600;
  text-align: left;
}
.worksy-prose .selectedCell::after {
  content: '';
  position: absolute;
  inset: 0;
  background: color-mix(in srgb, var(--color-primary) 15%, transparent);
  pointer-events: none;
}
.worksy-prose .column-resize-handle {
  position: absolute;
  right: -2px;
  top: 0;
  bottom: 0;
  width: 4px;
  background: var(--color-primary);
  cursor: col-resize;
}

.worksy-prose p.is-editor-empty:first-child::before {
  content: attr(data-placeholder);
  float: left;
  color: var(--color-text-faint);
  pointer-events: none;
  height: 0;
}
</style>
