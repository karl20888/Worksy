<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue'
import { ElMessage, ElMessageBox, type UploadRawFile } from 'element-plus'
import { Delete, Download, UploadFilled } from '@element-plus/icons-vue'
import { useProjectStore } from '@/stores/project'
import { useAuthStore } from '@/stores/auth'
import {
  createWorkItem,
  getWorkItem,
  updateWorkItem,
  PRIORITY_META,
  TYPE_META,
  type WorkItem,
  type WorkItemPriority,
  type WorkItemType,
} from '@/api/workItems'
import {
  deleteAttachment,
  downloadAttachment,
  humanSize,
  listAttachments,
  uploadAttachment,
  type Attachment,
} from '@/api/attachments'

const props = defineProps<{
  modelValue: boolean
  /** 创建时指定默认类型 */
  defaultType?: WorkItemType
  /** 创建时默认绑到的迭代 */
  defaultIterationId?: number | null
  /** 创建时默认状态（看板里点列内 + 用） */
  defaultStatus?: 'backlog' | 'doing' | 'reviewing' | 'done'
  /** 编辑模式：传入 id */
  editingId?: number | null
}>()
const emit = defineEmits<{
  (e: 'update:modelValue', v: boolean): void
  (e: 'saved', item: WorkItem): void
}>()

const store = useProjectStore()
const auth = useAuthStore()
const loading = ref(false)
const submitting = ref(false)
const isEdit = computed(() => props.editingId != null)

const attachments = ref<Attachment[]>([])
const attachmentsLoading = ref(false)
const uploading = ref(false)

const form = reactive({
  type: 'task' as WorkItemType,
  title: '',
  description: '',
  priority: 'p2' as WorkItemPriority,
  assignee_id: null as number | null,
  iteration_id: null as number | null,
  estimate_hours: undefined as number | undefined,
  start_date: '' as string,
  due_date: '' as string,
  status: 'backlog' as 'backlog' | 'doing' | 'reviewing' | 'done',
  // bug extras
  severity: '' as string,
  reproduce_steps: '' as string,
})

function reset() {
  form.type = props.defaultType ?? 'task'
  form.title = ''
  form.description = ''
  form.priority = 'p2'
  form.assignee_id = null
  form.iteration_id = props.defaultIterationId ?? store.selectedIterationId
  form.estimate_hours = undefined
  form.start_date = ''
  form.due_date = ''
  form.status = props.defaultStatus ?? 'backlog'
  form.severity = ''
  form.reproduce_steps = ''
  attachments.value = []
}

async function loadEdit(id: number) {
  loading.value = true
  try {
    const wi = await getWorkItem(id)
    form.type = wi.type
    form.title = wi.title
    form.description = wi.description ?? ''
    form.priority = wi.priority
    form.assignee_id = wi.assignee_id
    form.iteration_id = wi.iteration_id
    form.estimate_hours = wi.estimate_hours ?? undefined
    form.start_date = wi.start_date ?? ''
    form.due_date = wi.due_date ?? ''
    form.status = wi.status
    form.severity = (wi.extras as { severity?: string })?.severity ?? ''
    form.reproduce_steps = (wi.extras as { reproduce_steps?: string })?.reproduce_steps ?? ''
  } finally {
    loading.value = false
  }
  await refreshAttachments(id)
}

async function refreshAttachments(workItemId: number) {
  attachmentsLoading.value = true
  try {
    attachments.value = await listAttachments('work_item', workItemId)
  } finally {
    attachmentsLoading.value = false
  }
}

async function onUpload(file: UploadRawFile) {
  if (!props.editingId) return false
  uploading.value = true
  try {
    await uploadAttachment('work_item', props.editingId, file as File)
    ElMessage.success(`已上传 ${file.name}`)
    await refreshAttachments(props.editingId)
  } finally {
    uploading.value = false
  }
  return false // 阻止 ElUpload 自动上传，我们已自行处理
}

async function onDeleteAttachment(a: Attachment) {
  await ElMessageBox.confirm(`确认删除附件「${a.filename}」？`, '提示', { type: 'warning' })
  await deleteAttachment(a.id)
  ElMessage.success('已删除附件')
  if (props.editingId) await refreshAttachments(props.editingId)
}

function canDeleteAttachment(a: Attachment) {
  if (a.uploader_id === auth.user?.id) return true
  if (auth.isSuperAdmin) return true
  return store.canManage
}

watch(
  () => props.modelValue,
  (v) => {
    if (v) {
      if (props.editingId != null) {
        loadEdit(props.editingId)
      } else {
        reset()
      }
    }
  },
)

async function onSubmit() {
  if (!store.current) return
  if (form.title.trim().length === 0) {
    ElMessage.warning('请填写标题')
    return
  }
  submitting.value = true
  try {
    const extras: Record<string, unknown> = {}
    if (form.type === 'bug') {
      if (form.severity) extras.severity = form.severity
      if (form.reproduce_steps) extras.reproduce_steps = form.reproduce_steps
    }
    if (isEdit.value) {
      const updated = await updateWorkItem(props.editingId!, {
        title: form.title,
        description: form.description,
        priority: form.priority,
        assignee_id: form.assignee_id,
        iteration_id: form.iteration_id,
        estimate_hours: form.estimate_hours ?? null,
        start_date: form.start_date || null,
        due_date: form.due_date || null,
        status: form.status,
        extras,
      })
      ElMessage.success('已保存')
      emit('saved', updated)
    } else {
      const created = await createWorkItem(store.current.id, {
        type: form.type,
        title: form.title,
        description: form.description || undefined,
        priority: form.priority,
        assignee_id: form.assignee_id,
        iteration_id: form.iteration_id,
        estimate_hours: form.estimate_hours,
        start_date: form.start_date || undefined,
        due_date: form.due_date || undefined,
        extras,
      })
      ElMessage.success(`已创建 ${created.key}`)
      emit('saved', created)
    }
    emit('update:modelValue', false)
  } finally {
    submitting.value = false
  }
}

const PRIORITY_OPTIONS: WorkItemPriority[] = ['p0', 'p1', 'p2', 'p3']
const TYPE_OPTIONS: WorkItemType[] = ['requirement', 'task', 'bug']
const SEVERITY_OPTIONS = ['blocker', 'critical', 'major', 'minor', 'trivial']
</script>

<template>
  <el-dialog
    :model-value="modelValue"
    :title="isEdit ? '编辑工作项' : '新建工作项'"
    width="600px"
    @update:model-value="(v: boolean) => emit('update:modelValue', v)"
  >
    <div v-loading="loading">
      <el-form label-position="top">
        <el-row :gutter="12">
          <el-col :span="8">
            <el-form-item label="类型">
              <el-select v-model="form.type" :disabled="isEdit" style="width: 100%">
                <el-option
                  v-for="t in TYPE_OPTIONS"
                  :key="t"
                  :label="TYPE_META[t].label"
                  :value="t"
                />
              </el-select>
            </el-form-item>
          </el-col>
          <el-col :span="8">
            <el-form-item label="优先级">
              <el-select v-model="form.priority" style="width: 100%">
                <el-option
                  v-for="p in PRIORITY_OPTIONS"
                  :key="p"
                  :label="PRIORITY_META[p].label"
                  :value="p"
                />
              </el-select>
            </el-form-item>
          </el-col>
          <el-col :span="8">
            <el-form-item v-if="isEdit" label="状态">
              <el-select v-model="form.status" style="width: 100%">
                <el-option label="待办" value="backlog" />
                <el-option label="进行中" value="doing" />
                <el-option label="待评审" value="reviewing" />
                <el-option label="已完成" value="done" />
              </el-select>
            </el-form-item>
          </el-col>
        </el-row>

        <el-form-item label="标题" required>
          <el-input v-model="form.title" placeholder="一句话描述要做什么" maxlength="200" />
        </el-form-item>

        <el-form-item label="描述（Markdown）">
          <el-input v-model="form.description" type="textarea" :rows="4" maxlength="5000" />
        </el-form-item>

        <el-row :gutter="12">
          <el-col :span="12">
            <el-form-item label="经办人">
              <el-select v-model="form.assignee_id" clearable style="width: 100%" placeholder="选择项目成员">
                <el-option
                  v-for="m in store.members"
                  :key="m.user_id"
                  :label="`${m.display_name} (@${m.username})`"
                  :value="m.user_id"
                />
              </el-select>
            </el-form-item>
          </el-col>
          <el-col :span="12">
            <el-form-item label="归属迭代">
              <el-select v-model="form.iteration_id" clearable style="width: 100%" placeholder="未排迭代">
                <el-option
                  v-for="it in store.iterations"
                  :key="it.id"
                  :label="`${it.name} (${it.status})`"
                  :value="it.id"
                />
              </el-select>
            </el-form-item>
          </el-col>
        </el-row>

        <el-row :gutter="12">
          <el-col :span="8">
            <el-form-item label="预估工时（h）">
              <el-input-number v-model="form.estimate_hours" :min="0" :step="0.5" style="width: 100%" />
            </el-form-item>
          </el-col>
          <el-col :span="8">
            <el-form-item label="开始日期">
              <el-date-picker
                v-model="form.start_date"
                type="date"
                value-format="YYYY-MM-DD"
                style="width: 100%"
              />
            </el-form-item>
          </el-col>
          <el-col :span="8">
            <el-form-item label="截止日期">
              <el-date-picker
                v-model="form.due_date"
                type="date"
                value-format="YYYY-MM-DD"
                style="width: 100%"
              />
            </el-form-item>
          </el-col>
        </el-row>

        <template v-if="form.type === 'bug'">
          <el-divider content-position="left">Bug 专属</el-divider>
          <el-form-item label="严重度">
            <el-select v-model="form.severity" clearable style="width: 100%">
              <el-option v-for="s in SEVERITY_OPTIONS" :key="s" :label="s" :value="s" />
            </el-select>
          </el-form-item>
          <el-form-item label="复现步骤">
            <el-input
              v-model="form.reproduce_steps"
              type="textarea"
              :rows="3"
              placeholder="1. ... 2. ... 期望: ... 实际: ..."
            />
          </el-form-item>
        </template>

        <template v-if="isEdit">
          <el-divider content-position="left">附件</el-divider>
          <div class="attachments" v-loading="attachmentsLoading">
            <el-empty
              v-if="attachments.length === 0"
              description="还没有附件"
              :image-size="60"
            />
            <div v-else class="attach-list">
              <div v-for="a in attachments" :key="a.id" class="attach-row">
                <div class="attach-info">
                  <div class="attach-name">{{ a.filename }}</div>
                  <div class="text-muted attach-meta">
                    {{ a.mime }} · {{ humanSize(a.size_bytes) }} · 上传于
                    {{ new Date(a.created_at).toLocaleString() }}
                  </div>
                </div>
                <div class="attach-ops">
                  <el-button
                    link
                    size="small"
                    :icon="Download"
                    @click="downloadAttachment(a.id, a.filename)"
                  >
                    下载
                  </el-button>
                  <el-button
                    v-if="canDeleteAttachment(a)"
                    link
                    size="small"
                    type="danger"
                    :icon="Delete"
                    @click="onDeleteAttachment(a)"
                  >
                    删除
                  </el-button>
                </div>
              </div>
            </div>
            <el-upload
              :show-file-list="false"
              :before-upload="onUpload"
              :disabled="uploading"
              class="upload-area"
            >
              <el-button :icon="UploadFilled" :loading="uploading">添加附件</el-button>
              <template #tip>
                <span class="text-muted upload-tip">单个文件限 20MB</span>
              </template>
            </el-upload>
          </div>
        </template>
      </el-form>
    </div>
    <template #footer>
      <el-button @click="emit('update:modelValue', false)">取消</el-button>
      <el-button type="primary" :loading="submitting" @click="onSubmit">
        {{ isEdit ? '保存' : '创建' }}
      </el-button>
    </template>
  </el-dialog>
</template>

<style scoped>
.attachments {
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.attach-list {
  display: flex;
  flex-direction: column;
  gap: 6px;
  max-height: 200px;
  overflow-y: auto;
}
.attach-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 8px 10px;
  border: 1px solid var(--worksy-border);
  border-radius: 6px;
  background: #fafbfc;
}
.attach-info {
  flex: 1;
  min-width: 0;
}
.attach-name {
  font-weight: 500;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.attach-meta {
  font-size: 12px;
}
.attach-ops {
  display: flex;
  gap: 4px;
  flex-shrink: 0;
}
.upload-area {
  display: flex;
  align-items: center;
  gap: 10px;
}
.upload-tip {
  font-size: 12px;
}
</style>
