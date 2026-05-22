<script setup lang="ts">
import {
  ChevronDown,
  ChevronRight,
  File as FileIcon,
  Folder,
  Pencil,
  Plus,
  Trash2,
} from 'lucide-vue-next'
import type { DocumentTreeNode } from '@/api/documents'

defineProps<{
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
}>()

function onRowClick(n: DocumentTreeNode) {
  if (n.kind === 'folder') emit('toggle', n.id)
  else emit('click', n)
}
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
      <FileIcon v-else :size="14" class="text-[var(--color-text-muted)] shrink-0" />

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

      <span v-if="canEdit" class="hidden group-hover:inline-flex items-center gap-1.5">
        <Plus
          v-if="node.kind === 'folder'"
          :size="12"
          class="text-[var(--color-text-muted)] hover:text-[var(--color-primary)]"
          title="在此目录下新建文档"
          @click.stop="emit('create', 'doc', node.id)"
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
    />
  </div>
</template>
