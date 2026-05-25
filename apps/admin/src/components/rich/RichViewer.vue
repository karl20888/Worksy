<script setup lang="ts">
import { onBeforeUnmount, watch } from 'vue'
import { useEditor, EditorContent } from '@tiptap/vue-3'
import StarterKit from '@tiptap/starter-kit'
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
    StarterKit.configure({ heading: { levels: [1, 2, 3] } }),
    Image.configure({ inline: false, allowBase64: true }),
    Typography,
    TaskList,
    TaskItem.configure({ nested: true }),
    Table,
    TableRow,
    TableCell,
    TableHeader,
    Markdown.configure({ html: false, tightLists: true }),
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

onBeforeUnmount(() => {
  editor.value?.destroy()
})
</script>

<template>
  <EditorContent v-if="editor" :editor="editor" />
</template>
