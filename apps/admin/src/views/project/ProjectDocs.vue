<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { ElMessage, ElMessageBox } from 'element-plus'
import { Plus, FolderAdd, Document, Folder, Delete, EditPen, Clock } from '@element-plus/icons-vue'
import { MdEditor, MdPreview } from 'md-editor-v3'
import 'md-editor-v3/lib/style.css'
import 'md-editor-v3/lib/preview.css'

import { useProjectStore } from '@/stores/project'
import { useAuthStore } from '@/stores/auth'
import {
  buildTree,
  createDocument,
  deleteDocument,
  getDocument,
  getRevision,
  listDocuments,
  listRevisions,
  updateDocument,
  type DocumentBrief,
  type DocumentDetail,
  type DocumentTreeNode,
  type RevisionView,
} from '@/api/documents'

const store = useProjectStore()
const auth = useAuthStore()

const docs = ref<DocumentBrief[]>([])
const tree = computed<DocumentTreeNode[]>(() => buildTree(docs.value))
const treeLoading = ref(false)

const selected = ref<DocumentDetail | null>(null)
const editorContent = ref('')
const dirty = computed(() => selected.value && editorContent.value !== (selected.value.content ?? ''))
const saving = ref(false)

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
  selected.value = await getDocument(id)
  editorContent.value = selected.value.content ?? ''
  viewingRevisionId.value = null
  viewingRevisionContent.value = null
  revisions.value = await listRevisions(id)
}

async function onTreeNodeClick(node: DocumentTreeNode) {
  if (node.kind === 'doc') {
    await openDoc(node.id)
  }
}

async function onCreate(kind: 'doc' | 'folder', parentId: number | null) {
  if (!store.current) return
  const { value: title } = await ElMessageBox.prompt(
    kind === 'folder' ? '新建文件夹' : '新建文档',
    '请输入名称',
    { confirmButtonText: '创建', cancelButtonText: '取消' },
  ).catch(() => ({ value: null as string | null }))
  if (!title) return
  const created = await createDocument(store.current.id, {
    title,
    kind,
    parent_id: parentId,
    content: kind === 'doc' ? `# ${title}\n\n` : undefined,
  })
  ElMessage.success(kind === 'folder' ? '已创建文件夹' : '已创建文档')
  await refreshTree()
  if (kind === 'doc') {
    await openDoc(created.id)
  }
}

async function onRename(node: DocumentTreeNode) {
  const { value: title } = await ElMessageBox.prompt('重命名', '新名称', {
    inputValue: node.title,
    confirmButtonText: '保存',
    cancelButtonText: '取消',
  }).catch(() => ({ value: null as string | null }))
  if (!title || title === node.title) return
  await updateDocument(node.id, { title })
  ElMessage.success('已重命名')
  await refreshTree()
  if (selected.value?.id === node.id) {
    selected.value = { ...selected.value, title }
  }
}

async function onDelete(node: DocumentTreeNode) {
  await ElMessageBox.confirm(
    `确认删除${node.kind === 'folder' ? '文件夹' : '文档'}「${node.title}」？`,
    '提示',
    { type: 'warning' },
  )
  await deleteDocument(node.id)
  ElMessage.success('已删除')
  await refreshTree()
  if (selected.value?.id === node.id) {
    selected.value = null
    editorContent.value = ''
  }
}

async function save(saveRevision: boolean) {
  if (!selected.value) return
  if (saveRevision && !editorContent.value.trim()) {
    ElMessage.warning('空内容不建议存版本')
    return
  }
  let note: string | undefined
  if (saveRevision) {
    const r = await ElMessageBox.prompt('版本备注（可选）', '另存为新版本', {
      inputValue: `${new Date().toLocaleString()}`,
      confirmButtonText: '保存',
      cancelButtonText: '取消',
    }).catch(() => ({ value: null as string | null }))
    if (r.value == null) return
    note = r.value || undefined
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
    ElMessage.success(saveRevision ? `已保存为 v${updated.version}` : '已保存草稿')
    if (saveRevision) {
      revisions.value = await listRevisions(selected.value.id)
    }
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
  await ElMessageBox.confirm('用当前版本快照覆盖工作区内容？（仍可再次保存为新版本）', '提示', {
    type: 'warning',
  })
  editorContent.value = viewingRevisionContent.value
  exitRevisionView()
  ElMessage.info('已载入工作区，记得另存为新版本')
}

watch(
  () => store.current?.id,
  (v, old) => {
    if (v !== old) {
      selected.value = null
      editorContent.value = ''
      revisions.value = []
      refreshTree()
    }
  },
)
onMounted(refreshTree)

const authorLabel = (uid: number) => store.memberOf(uid)?.display_name ?? `#${uid}`
</script>

<template>
  <div class="docs">
    <div class="tree-pane" v-loading="treeLoading">
      <div class="tree-head">
        <span class="title">目录</span>
        <el-button-group v-if="canEdit">
          <el-button size="small" :icon="FolderAdd" @click="onCreate('folder', null)">文件夹</el-button>
          <el-button size="small" type="primary" :icon="Plus" @click="onCreate('doc', null)">
            文档
          </el-button>
        </el-button-group>
      </div>
      <el-empty v-if="tree.length === 0" description="还没有文档" :image-size="80" />
      <el-tree
        v-else
        :data="tree"
        :props="{ label: 'title', children: 'children' }"
        node-key="id"
        :expand-on-click-node="false"
        @node-click="(n: unknown) => onTreeNodeClick(n as DocumentTreeNode)"
      >
        <template #default="{ node, data }">
          <div class="tree-node">
            <el-icon class="icon">
              <Folder v-if="(data as DocumentTreeNode).kind === 'folder'" />
              <Document v-else />
            </el-icon>
            <span class="label" :class="{ active: selected?.id === (data as DocumentTreeNode).id }">
              {{ node.label }}
            </span>
            <span class="actions" v-if="canEdit">
              <el-icon
                v-if="(data as DocumentTreeNode).kind === 'folder'"
                title="在此目录下新建文档"
                @click.stop="onCreate('doc', (data as DocumentTreeNode).id)"
              >
                <Plus />
              </el-icon>
              <el-icon title="重命名" @click.stop="onRename(data as DocumentTreeNode)">
                <EditPen />
              </el-icon>
              <el-icon v-if="canManage" title="删除" class="danger" @click.stop="onDelete(data as DocumentTreeNode)">
                <Delete />
              </el-icon>
            </span>
          </div>
        </template>
      </el-tree>
    </div>

    <div class="editor-pane">
      <el-empty v-if="!selected" description="左侧选择一个文档开始编辑" />
      <template v-else>
        <div class="doc-head">
          <h2>{{ selected.title }}</h2>
          <div class="meta">
            <el-tag size="small">v{{ selected.version }}</el-tag>
            <span class="text-muted">作者: {{ authorLabel(selected.author_id) }}</span>
            <span class="text-muted">更新: {{ new Date(selected.updated_at).toLocaleString() }}</span>
          </div>
          <div class="ops">
            <el-button :disabled="!dirty || !canEdit" :loading="saving" @click="save(false)">
              保存草稿
            </el-button>
            <el-button
              type="primary"
              :disabled="!canEdit"
              :loading="saving"
              @click="save(true)"
            >
              另存为新版本
            </el-button>
          </div>
        </div>

        <div v-if="viewingRevisionId" class="rev-view">
          <el-alert
            type="warning"
            :closable="false"
            show-icon
            class="rev-alert"
          >
            <template #title>
              正在预览历史版本（只读）
              <el-button link size="small" type="primary" @click="restoreRevision">
                载入此版本到工作区
              </el-button>
              <el-button link size="small" @click="exitRevisionView">退出预览</el-button>
            </template>
          </el-alert>
          <MdPreview :model-value="viewingRevisionContent ?? ''" />
        </div>
        <MdEditor
          v-else
          v-model="editorContent"
          language="zh-CN"
          :preview="false"
          style="flex: 1; min-height: 0"
        />
      </template>
    </div>

    <div v-if="selected" class="rev-pane">
      <div class="rev-head">
        <el-icon><Clock /></el-icon>
        <span>历史版本 ({{ revisions.length }})</span>
      </div>
      <el-empty v-if="revisions.length === 0" description="尚未存版本" :image-size="60" />
      <div v-else class="rev-list">
        <div
          v-for="r in revisions"
          :key="r.id"
          class="rev-item"
          :class="{ active: viewingRevisionId === r.id }"
          @click="viewRevision(r)"
        >
          <div class="rev-line">
            <el-tag size="small" type="primary">v{{ r.version }}</el-tag>
            <span class="rev-author">{{ authorLabel(r.author_id) }}</span>
          </div>
          <div class="rev-note">{{ r.note || '（无备注）' }}</div>
          <div class="text-muted rev-time">{{ new Date(r.created_at).toLocaleString() }}</div>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.docs {
  display: grid;
  grid-template-columns: 260px 1fr 260px;
  gap: 12px;
  height: calc(100vh - 240px);
  min-height: 480px;
}
.tree-pane,
.rev-pane,
.editor-pane {
  background: var(--worksy-surface);
  border: 1px solid var(--worksy-border);
  border-radius: 8px;
  padding: 10px 12px;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.tree-head,
.rev-head,
.doc-head {
  display: flex;
  align-items: center;
  gap: 8px;
}
.tree-head {
  justify-content: space-between;
  margin-bottom: 8px;
}
.tree-head .title {
  font-weight: 600;
}
.tree-node {
  display: flex;
  align-items: center;
  gap: 4px;
  flex: 1;
  padding: 2px 0;
  font-size: 13px;
}
.tree-node .icon {
  color: var(--worksy-text-muted);
}
.tree-node .label {
  flex: 1;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.tree-node .label.active {
  color: var(--worksy-primary);
  font-weight: 600;
}
.tree-node .actions {
  display: none;
  gap: 6px;
}
.tree-node:hover .actions {
  display: inline-flex;
}
.tree-node .actions .el-icon {
  cursor: pointer;
  color: var(--worksy-text-muted);
}
.tree-node .actions .el-icon:hover {
  color: var(--worksy-primary);
}
.tree-node .actions .el-icon.danger:hover {
  color: #f56c6c;
}

.editor-pane {
  display: flex;
  flex-direction: column;
}
.doc-head {
  flex-direction: column;
  align-items: stretch;
  gap: 8px;
  margin-bottom: 8px;
}
.doc-head h2 {
  margin: 0;
  font-size: 18px;
}
.doc-head .meta {
  display: flex;
  align-items: center;
  gap: 10px;
  font-size: 13px;
}
.doc-head .ops {
  display: flex;
  justify-content: flex-end;
  gap: 6px;
}
.rev-view {
  flex: 1;
  overflow: auto;
}
.rev-alert {
  margin-bottom: 8px;
}

.rev-head {
  font-weight: 600;
  margin-bottom: 8px;
}
.rev-list {
  display: flex;
  flex-direction: column;
  gap: 6px;
  overflow-y: auto;
}
.rev-item {
  padding: 8px 10px;
  border: 1px solid var(--worksy-border);
  border-radius: 6px;
  cursor: pointer;
  transition: background 0.15s;
}
.rev-item:hover {
  background: #f7faff;
}
.rev-item.active {
  border-color: var(--worksy-primary);
  background: #ecf5ff;
}
.rev-line {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-bottom: 4px;
}
.rev-author {
  font-size: 12px;
  color: var(--worksy-text-muted);
}
.rev-note {
  font-size: 13px;
  margin-bottom: 4px;
}
.rev-time {
  font-size: 11px;
}
</style>
