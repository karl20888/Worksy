<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { toast, confirmDialog, promptDialog } from '@/ui'
import {
  AlertTriangle,
  Clock,
  Download,
  FileUp,
  FolderPlus,
  History,
  Loader2,
  Plus,
  X,
} from 'lucide-vue-next'
import RichEditor from '@/components/rich/RichEditor.vue'
import RichViewer from '@/components/rich/RichViewer.vue'
import ReferenceBacklinks from '@/components/ReferenceBacklinks.vue'
import FilePreview from '@/components/preview/FilePreview.vue'

import { useProjectStore } from '@/stores/project'
import CommentSection from '@/components/CommentSection.vue'
import EmptyArt from '@/components/EmptyArt.vue'
import DocsTreeNode from './DocsTreeNode.vue'
import {
  buildTree,
  createDocument,
  deleteDocument,
  getDocument,
  getRevision,
  listDocuments,
  listRevisions,
  updateDocument,
  uploadDocumentFile,
  type DocumentBrief,
  type DocumentDetail,
  type DocumentTreeNode,
  type RevisionView,
} from '@/api/documents'
import { downloadAttachment, humanSize } from '@/api/attachments'
import { UiBadge, UiButton } from '@/ui'

// 50MB，须与后端 MAX_UPLOAD_BYTES 默认值对齐
const MAX_UPLOAD_BYTES = 50 * 1024 * 1024

const store = useProjectStore()

const docs = ref<DocumentBrief[]>([])
const tree = computed<DocumentTreeNode[]>(() => buildTree(docs.value))
const treeLoading = ref(false)

const selected = ref<DocumentDetail | null>(null)
const editorContent = ref('')
const dirty = computed(() => selected.value && editorContent.value !== (selected.value.content ?? ''))
const saving = ref(false)

// 资料库文件节点预览 / 上传
const selectedFile = ref<DocumentTreeNode | null>(null)
const uploadInput = ref<HTMLInputElement | null>(null)
const uploading = ref(false)
const uploadParentId = ref<number | null>(null)

const revisions = ref<RevisionView[]>([])
const viewingRevisionId = ref<number | null>(null)
const viewingRevisionContent = ref<string | null>(null)

const canEdit = computed(() => store.myRole != null && store.myRole !== 'guest')
const canManage = computed(() => store.canManage)

async function refreshTree() {
  if (!store.current) return
  treeLoading.value = true
  try {
    docs.value = await listDocuments(store.current.id)
  } finally {
    treeLoading.value = false
  }
}

async function openDoc(id: number) {
  selectedFile.value = null
  selected.value = await getDocument(id)
  editorContent.value = selected.value.content ?? ''
  viewingRevisionId.value = null
  viewingRevisionContent.value = null
  revisions.value = await listRevisions(id)
}

function openFile(node: DocumentTreeNode) {
  selected.value = null
  editorContent.value = ''
  selectedFile.value = node
}

async function onTreeNodeClick(node: DocumentTreeNode) {
  if (node.kind === 'doc') await openDoc(node.id)
  else if (node.kind === 'file') openFile(node)
}

// ====== 上传文件 ======
function triggerUpload(parentId: number | null) {
  uploadParentId.value = parentId
  uploadInput.value?.click()
}

async function onFileChosen(e: Event) {
  const input = e.target as HTMLInputElement
  const file = input.files?.[0]
  input.value = '' // 复位，方便再次选同一文件
  if (!file || !store.current) return
  if (file.size > MAX_UPLOAD_BYTES) {
    toast.warning(`文件超过 50MB 限制（${humanSize(file.size)}）`)
    return
  }
  uploading.value = true
  try {
    const created = await uploadDocumentFile(store.current.id, file, uploadParentId.value)
    toast.success(`已上传「${created.title}」`)
    await refreshTree()
    // 上传后自动选中预览（DocumentBrief 携带 attachment_id/mime/size，可直接当文件节点用）
    openFile({ ...created, children: [] })
  } catch {
    toast.error('上传失败')
  } finally {
    uploading.value = false
  }
}

async function downloadFileNode(node: DocumentTreeNode | null) {
  if (!node || node.attachment_id == null) return
  try {
    await downloadAttachment(node.attachment_id, node.title)
  } catch {
    toast.error('下载失败')
  }
}

async function onCreate(kind: 'doc' | 'folder', parentId: number | null) {
  if (!store.current) return
  const title = await promptDialog({
    title: kind === 'folder' ? '新建文件夹' : '新建文档',
    placeholder: kind === 'folder' ? '文件夹名称' : '文档名称',
    confirmText: '创建',
  })
  if (!title) return
  const created = await createDocument(store.current.id, {
    title,
    kind,
    parent_id: parentId,
    content: kind === 'doc' ? `# ${title}\n\n` : undefined,
  })
  toast.success(kind === 'folder' ? '已创建文件夹' : '已创建文档')
  await refreshTree()
  if (kind === 'doc') await openDoc(created.id)
}

async function onRename(node: DocumentTreeNode) {
  const title = await promptDialog({
    title: '重命名',
    defaultValue: node.title,
    confirmText: '保存',
  })
  if (!title || title === node.title) return
  await updateDocument(node.id, { title })
  toast.success('已重命名')
  await refreshTree()
  if (selected.value?.id === node.id) {
    selected.value = { ...selected.value, title }
  }
  if (selectedFile.value?.id === node.id) {
    selectedFile.value = { ...selectedFile.value, title }
  }
}

const kindLabel = (k: DocumentTreeNode['kind']) =>
  k === 'folder' ? '文件夹' : k === 'file' ? '文件' : '文档'

async function onDelete(node: DocumentTreeNode) {
  if (!(await confirmDialog({
    message: `确认删除${kindLabel(node.kind)}「${node.title}」？`,
    type: 'danger',
  }))) return
  await deleteDocument(node.id)
  toast.success('已删除')
  await refreshTree()
  if (selected.value?.id === node.id) {
    selected.value = null
    editorContent.value = ''
  }
  if (selectedFile.value?.id === node.id) {
    selectedFile.value = null
  }
}

async function save(saveRevision: boolean) {
  if (!selected.value) return
  if (saveRevision && !editorContent.value.trim()) {
    toast.warning('空内容不建议存版本')
    return
  }
  let note: string | undefined
  if (saveRevision) {
    const input = await promptDialog({
      title: '另存为新版本',
      message: '给这个版本写个备注（可选）',
      defaultValue: new Date().toLocaleString(),
      placeholder: '版本备注',
      confirmText: '保存',
    })
    if (input == null) return
    note = input || undefined
  }
  saving.value = true
  try {
    const updated = await updateDocument(selected.value.id, {
      content: editorContent.value,
      save_revision: saveRevision,
      revision_note: note,
    })
    selected.value = updated
    editorContent.value = updated.content ?? ''
    toast.success(saveRevision ? `已保存为 v${updated.version}` : '已保存草稿')
    if (saveRevision) revisions.value = await listRevisions(selected.value.id)
    await refreshTree()
  } finally {
    saving.value = false
  }
}

async function viewRevision(rev: RevisionView) {
  viewingRevisionId.value = rev.id
  const detail = await getRevision(rev.id)
  viewingRevisionContent.value = detail.content
}

function exitRevisionView() {
  viewingRevisionId.value = null
  viewingRevisionContent.value = null
}

async function restoreRevision() {
  if (!selected.value || viewingRevisionContent.value == null) return
  if (!(await confirmDialog({
    message: '用当前版本快照覆盖工作区内容？（仍可再次保存为新版本）',
    type: 'warning',
  }))) return
  editorContent.value = viewingRevisionContent.value
  exitRevisionView()
  toast.info('已载入工作区，记得另存为新版本')
}

watch(
  () => store.current?.id,
  (v, old) => {
    if (v !== old) {
      selected.value = null
      selectedFile.value = null
      editorContent.value = ''
      revisions.value = []
      refreshTree()
    }
  },
)
const route = useRoute()
onMounted(async () => {
  await refreshTree()
  // 深链：?doc=:id 自动打开对应文档（文档引用 chip 跳转用）
  const docId = Number(route.query.doc)
  if (docId) openDoc(docId).catch(() => {})
})
// SPA 内 query.doc 变化也跟随打开
watch(
  () => route.query.doc,
  (v) => {
    const docId = Number(v)
    if (docId && docId !== selected.value?.id) openDoc(docId).catch(() => {})
  },
)

const authorLabel = (uid: number) => store.memberOf(uid)?.display_name ?? `#${uid}`

const showRevisions = ref(false)

const expanded = ref<Set<number>>(new Set())
function toggleExpand(id: number) {
  const next = new Set(expanded.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
  expanded.value = next
}
</script>

<template>
  <div
    class="grid gap-3 min-h-[480px] h-full transition-[grid-template-columns] duration-200"
    :class="selected && showRevisions ? 'grid-cols-[260px_1fr_280px]' : 'grid-cols-[260px_1fr]'"
  >
    <!-- ============ 左：目录树 ============ -->
    <div class="flex flex-col overflow-hidden rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] p-2.5">
      <div class="flex items-center justify-between mb-2 gap-1">
        <span class="font-semibold text-[var(--color-text)] shrink-0">资料库</span>
        <div v-if="canEdit" class="flex items-center gap-1">
          <UiButton variant="ghost" size="sm" title="新建文件夹" @click="onCreate('folder', null)">
            <FolderPlus :size="13" />
          </UiButton>
          <UiButton variant="ghost" size="sm" title="新建文档" @click="onCreate('doc', null)">
            <Plus :size="13" />
          </UiButton>
          <UiButton
            variant="primary"
            size="sm"
            :loading="uploading"
            title="上传文件到根目录"
            @click="triggerUpload(null)"
          >
            <FileUp :size="13" /> 上传
          </UiButton>
        </div>
      </div>
      <!-- 隐藏的文件选择器，triggerUpload 触发 -->
      <input
        ref="uploadInput"
        type="file"
        class="hidden"
        @change="onFileChosen"
      />

      <div
        v-if="treeLoading"
        class="inline-flex items-center gap-1.5 text-xs text-[var(--color-text-muted)] py-2"
      >
        <Loader2 :size="12" class="animate-spin" />
        加载中…
      </div>

      <EmptyArt v-else-if="tree.length === 0" type="box" title="还没有文档" />

      <div v-else class="flex-1 overflow-y-auto -mx-1">
        <DocsTreeNode
          v-for="n in tree"
          :key="n.id"
          :node="n"
          :selected-id="selected?.id ?? selectedFile?.id ?? null"
          :expanded="expanded"
          :can-edit="canEdit"
          :can-manage="canManage"
          :level="0"
          @click="onTreeNodeClick"
          @toggle="toggleExpand"
          @create="(kind, pid) => onCreate(kind, pid)"
          @rename="onRename"
          @delete="onDelete"
          @download="downloadFileNode"
          @upload="triggerUpload"
        />
      </div>
    </div>

    <!-- ============ 中：编辑器 ============ -->
    <div class="flex flex-col overflow-hidden rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] p-3">
      <!-- 文件预览（资料库文件节点） -->
      <template v-if="selectedFile">
        <div class="flex items-center gap-2 mb-3">
          <h2 class="m-0 flex-1 truncate text-lg font-bold text-[var(--color-text)]">
            {{ selectedFile.title }}
          </h2>
          <UiBadge v-if="selectedFile.size_bytes != null">
            {{ humanSize(selectedFile.size_bytes) }}
          </UiBadge>
          <UiButton variant="secondary" size="sm" @click="downloadFileNode(selectedFile)">
            <Download :size="14" /> 下载
          </UiButton>
        </div>
        <div class="flex-1 min-h-0 overflow-auto">
          <FilePreview
            :attachment-id="selectedFile.attachment_id ?? null"
            :filename="selectedFile.title"
            :mime="selectedFile.mime ?? ''"
            @download="downloadFileNode(selectedFile)"
          />
        </div>
      </template>

      <!-- 文档编辑器 -->
      <template v-else-if="selected">
        <div class="flex flex-col gap-2 mb-2">
          <h2 class="m-0 text-lg font-bold text-[var(--color-text)]">{{ selected.title }}</h2>
          <div class="flex items-center gap-2.5 text-[13px] text-[var(--color-text-muted)]">
            <UiBadge>v{{ selected.version }}</UiBadge>
            <span>作者: {{ authorLabel(selected.author_id) }}</span>
            <span>更新: {{ new Date(selected.updated_at).toLocaleString() }}</span>
          </div>
          <div class="flex items-center justify-end gap-1.5">
            <UiButton
              variant="ghost"
              size="sm"
              :class="showRevisions && 'bg-[var(--color-primary-soft)] text-[var(--color-primary)]'"
              @click="showRevisions = !showRevisions"
            >
              <History :size="13" />
              历史版本
              <span
                v-if="revisions.length > 0"
                class="ml-0.5 inline-flex items-center justify-center min-w-[18px] h-[18px] px-1 rounded-full text-[10px] font-bold bg-[var(--color-primary-soft)] text-[var(--color-primary)]"
              >
                {{ revisions.length }}
              </span>
            </UiButton>
            <UiButton
              variant="secondary"
              size="sm"
              :disabled="!dirty || !canEdit"
              :loading="saving"
              @click="save(false)"
            >
              保存草稿
            </UiButton>
            <UiButton
              variant="primary"
              size="sm"
              :disabled="!canEdit"
              :loading="saving"
              @click="save(true)"
            >
              另存为新版本
            </UiButton>
          </div>
        </div>

        <div v-if="viewingRevisionId" class="flex-1 overflow-auto">
          <div
            class="flex items-center gap-2 px-3 py-2 mb-2 rounded-md border border-[var(--color-warning)]
                   bg-[var(--color-warning-soft)] text-sm"
          >
            <AlertTriangle :size="14" class="text-[var(--color-warning)] shrink-0" />
            <span class="flex-1 text-[var(--color-warning)]">正在预览历史版本（只读）</span>
            <button type="button" class="text-[var(--color-primary)] text-xs hover:underline" @click="restoreRevision">
              载入此版本到工作区
            </button>
            <button type="button" class="text-[var(--color-text-muted)] text-xs hover:underline" @click="exitRevisionView">
              退出预览
            </button>
          </div>
          <RichViewer :model-value="viewingRevisionContent ?? ''" />
        </div>
        <RichEditor
          v-else
          v-model="editorContent"
          placeholder="在这里编写文档…"
          min-height="320px"
          class="flex-1 min-h-0"
        />

        <ReferenceBacklinks
          v-if="selected.kind === 'doc'"
          target-type="document"
          :target-id="selected.id"
          class="mt-3"
        />

        <CommentSection
          v-if="selected.kind === 'doc'"
          target-type="document"
          :target-id="selected.id"
        />
      </template>

      <!-- 空态 -->
      <EmptyArt v-else type="box" title="左侧选择文档预览，或上传文件到资料库" />
    </div>

    <!-- ============ 右：版本历史（默认收起，点头部按钮展开） ============ -->
    <div
      v-if="selected && showRevisions"
      class="flex flex-col overflow-hidden rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] p-2.5"
    >
      <div class="flex items-center gap-1.5 font-semibold mb-2 text-[var(--color-text)]">
        <Clock :size="14" />
        <span class="flex-1">历史版本 ({{ revisions.length }})</span>
        <button
          type="button"
          class="inline-flex items-center justify-center w-6 h-6 rounded text-[var(--color-text-muted)] hover:bg-[var(--color-surface-soft)] hover:text-[var(--color-text)] cursor-pointer"
          title="收起"
          @click="showRevisions = false"
        >
          <X :size="14" />
        </button>
      </div>
      <EmptyArt v-if="revisions.length === 0" type="box" title="尚未存版本" />
      <div v-else class="flex flex-col gap-1.5 overflow-y-auto">
        <button
          v-for="r in revisions"
          :key="r.id"
          type="button"
          class="text-left p-2.5 rounded-md border cursor-pointer transition-colors"
          :class="
            viewingRevisionId === r.id
              ? 'border-[var(--color-primary)] bg-[var(--color-primary-soft)]'
              : 'border-[var(--color-border)] hover:bg-[var(--color-surface-soft)]'
          "
          @click="viewRevision(r)"
        >
          <div class="flex items-center gap-1.5 mb-1">
            <UiBadge variant="primary">v{{ r.version }}</UiBadge>
            <span class="text-xs text-[var(--color-text-muted)]">{{ authorLabel(r.author_id) }}</span>
          </div>
          <div class="text-[13px] mb-1 text-[var(--color-text)]">{{ r.note || '（无备注）' }}</div>
          <div class="text-[11px] text-[var(--color-text-faint)]">
            {{ new Date(r.created_at).toLocaleString() }}
          </div>
        </button>
      </div>
    </div>
  </div>
</template>
