<script setup lang="ts">
import { computed } from 'vue'
import {
  ChevronDown,
  ChevronRight,
  Download,
  File as FileIcon,
  FileArchive,
  FileImage,
  FileSpreadsheet,
  FileText,
  FileType,
  FileUp,
  Film,
  Folder,
  Music,
  Pencil,
  Plus,
  Presentation,
  Trash2,
} from 'lucide-vue-next'
import { humanSize } from '@/api/attachments'
import type { DocumentTreeNode } from '@/api/documents'

const props = defineProps<{
  node: DocumentTreeNode
  selectedId: number | null
  expanded: Set<number>
  canEdit: boolean
  canManage: boolean
  level: number
}>()

const emit = defineEmits<{
  (e: 'click', n: DocumentTreeNode): void
  (e: 'toggle', id: number): void
  (e: 'create', kind: 'doc' | 'folder', parentId: number): void
  (e: 'rename', n: DocumentTreeNode): void
  (e: 'delete', n: DocumentTreeNode): void
  (e: 'download', n: DocumentTreeNode): void
  (e: 'upload', parentId: number): void
}>()

function onRowClick(n: DocumentTreeNode) {
  if (n.kind === 'folder') emit('toggle', n.id)
  else emit('click', n)
}

function extOf(name: string): string {
  const i = name.lastIndexOf('.')
  return i >= 0 ? name.slice(i + 1).toLowerCase() : ''
}

// 文件节点按扩展名 / mime 选类型图标
const fileIcon = computed(() => {
  const ext = extOf(props.node.title)
  const m = (props.node.mime ?? '').toLowerCase()
  if (ext === 'doc' || ext === 'docx' || m.includes('word')) return FileText
  if (ext === 'xls' || ext === 'xlsx' || ext === 'csv' || m.includes('sheet') || m.includes('excel'))
    return FileSpreadsheet
  if (ext === 'ppt' || ext === 'pptx' || m.includes('presentation') || m.includes('powerpoint'))
    return Presentation
  if (ext === 'pdf' || m === 'application/pdf') return FileType
  if (m.startsWith('image/') || ['png', 'jpg', 'jpeg', 'gif', 'webp', 'svg', 'bmp', 'ico'].includes(ext))
    return FileImage
  if (m.startsWith('video/') || ['mp4', 'webm', 'mov'].includes(ext)) return Film
  if (m.startsWith('audio/') || ['mp3', 'wav', 'm4a'].includes(ext)) return Music
  if (['zip', 'rar', '7z', 'gz', 'tar', 'xmind', 'mm', 'mmap'].includes(ext)) return FileArchive
  return FileIcon
})

const sizeLabel = computed(() =>
  props.node.kind === 'file' && props.node.size_bytes != null
    ? humanSize(props.node.size_bytes)
    : '',
)
</script>

<template>
  <div>
    <div
      class="group flex items-center gap-1 py-1 px-1.5 rounded-md cursor-pointer text-[13px] hover:bg-[var(--color-surface-soft)]"
      :class="selectedId === node.id && 'bg-[var(--color-primary-soft)]'"
      :style="{ paddingLeft: `${level * 12 + 6}px` }"
      @click="onRowClick(node)"
    >
      <template v-if="node.kind === 'folder'">
        <ChevronDown v-if="expanded.has(node.id)" :size="12" class="text-[var(--color-text-faint)] shrink-0" />
        <ChevronRight v-else :size="12" class="text-[var(--color-text-faint)] shrink-0" />
      </template>
      <span v-else class="w-3 shrink-0" />

      <Folder v-if="node.kind === 'folder'" :size="14" class="text-[var(--color-text-muted)] shrink-0" />
      <component
        :is="node.kind === 'file' ? fileIcon : FileIcon"
        v-else
        :size="14"
        class="text-[var(--color-text-muted)] shrink-0"
      />

      <span
        class="flex-1 truncate"
        :class="
          selectedId === node.id
            ? 'text-[var(--color-primary)] font-semibold'
            : 'text-[var(--color-text)]'
        "
      >
        {{ node.title }}
      </span>

      <span
        v-if="sizeLabel"
        class="shrink-0 text-[11px] text-[var(--color-text-faint)] group-hover:hidden"
      >
        {{ sizeLabel }}
      </span>

      <span v-if="canEdit" class="hidden group-hover:inline-flex items-center gap-1.5">
        <Plus
          v-if="node.kind === 'folder'"
          :size="12"
          class="text-[var(--color-text-muted)] hover:text-[var(--color-primary)]"
          title="在此目录下新建文档"
          @click.stop="emit('create', 'doc', node.id)"
        />
        <FileUp
          v-if="node.kind === 'folder'"
          :size="12"
          class="text-[var(--color-text-muted)] hover:text-[var(--color-primary)]"
          title="上传文件到此目录"
          @click.stop="emit('upload', node.id)"
        />
        <Download
          v-if="node.kind === 'file'"
          :size="12"
          class="text-[var(--color-text-muted)] hover:text-[var(--color-primary)]"
          title="下载"
          @click.stop="emit('download', node)"
        />
        <Pencil
          :size="12"
          class="text-[var(--color-text-muted)] hover:text-[var(--color-primary)]"
          title="重命名"
          @click.stop="emit('rename', node)"
        />
        <Trash2
          v-if="canManage"
          :size="12"
          class="text-[var(--color-text-muted)] hover:text-[var(--color-danger)]"
          title="删除"
          @click.stop="emit('delete', node)"
        />
      </span>
    </div>

    <DocsTreeNode
      v-for="c in node.children ?? []"
      v-show="node.kind === 'folder' && expanded.has(node.id)"
      :key="c.id"
      :node="c"
      :selected-id="selectedId"
      :expanded="expanded"
      :can-edit="canEdit"
      :can-manage="canManage"
      :level="level + 1"
      @click="(n) => emit('click', n)"
      @toggle="(id) => emit('toggle', id)"
      @create="(kind, pid) => emit('create', kind, pid)"
      @rename="(n) => emit('rename', n)"
      @delete="(n) => emit('delete', n)"
      @download="(n) => emit('download', n)"
      @upload="(pid) => emit('upload', pid)"
    />
  </div>
</template>
