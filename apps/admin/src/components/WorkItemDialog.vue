<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue'
import { toast, confirmDialog } from '@/ui'
import {
  Download,
  ExternalLink,
  Loader2,
  Maximize2,
  Minimize2,
  Trash2,
  UploadCloud,
  X,
} from 'lucide-vue-next'
import { useProjectStore } from '@/stores/project'
import { useAuthStore } from '@/stores/auth'
import {
  createWorkItem,
  getWorkItem,
  updateWorkItem,
  PRIORITY_META,
  STATUS_META,
  STORY_POINTS,
  TYPE_META,
  type DodChecklistItem,
  type WorkItem,
  type WorkItemPriority,
  type WorkItemStatus,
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
import CommentSection from '@/components/CommentSection.vue'
import WorkItemLinksSection from '@/components/WorkItemLinksSection.vue'
import { UiButton, UiDrawer, UiInput, UiSelect, UiTextarea, type SelectOption } from '@/ui'

const props = defineProps<{
  modelValue: boolean
  defaultType?: WorkItemType
  defaultIterationId?: number | null
  defaultStatus?: WorkItemStatus
  editingId?: number | null
  embedded?: boolean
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
  story_point: null as number | null,
  acceptance_criteria: '' as string,
  dod_checklist: [] as DodChecklistItem[],
  start_date: '' as string,
  due_date: '' as string,
  status: 'backlog' as WorkItemStatus,
  severity: '' as string,
  reproduce_steps: '' as string,
})

const USER_STORY_TEMPLATE = `## 用户故事
作为 [角色]，
我希望 [完成某事]，
以便 [获得价值]。

## 背景与细节
（详细描述）
`
const AC_TEMPLATE = `- Given [前置条件]
  When [操作]
  Then [预期结果]
`

function reset() {
  form.type = props.defaultType ?? 'task'
  form.title = ''
  form.description = ''
  form.priority = 'p2'
  form.assignee_id = null
  form.iteration_id = props.defaultIterationId ?? store.selectedIterationId
  form.estimate_hours = undefined
  form.story_point = null
  form.acceptance_criteria = ''
  form.dod_checklist = []
  form.start_date = ''
  form.due_date = ''
  form.status = props.defaultStatus ?? 'backlog'
  form.severity = ''
  form.reproduce_steps = ''
  attachments.value = []
  // 新建需求时预填用户故事模板
  if (form.type === 'requirement') {
    form.description = USER_STORY_TEMPLATE
    form.acceptance_criteria = AC_TEMPLATE
  }
}

function insertUserStoryTemplate() {
  if (form.description && !form.description.includes('用户故事')) {
    form.description = USER_STORY_TEMPLATE + '\n' + form.description
  } else {
    form.description = USER_STORY_TEMPLATE
  }
  if (!form.acceptance_criteria) {
    form.acceptance_criteria = AC_TEMPLATE
  }
}

const currentKey = ref<string>('')

async function loadEdit(id: number) {
  loading.value = true
  try {
    const wi = await getWorkItem(id)
    currentKey.value = wi.key
    form.type = wi.type
    form.title = wi.title
    form.description = wi.description ?? ''
    form.priority = wi.priority
    form.assignee_id = wi.assignee_id
    form.iteration_id = wi.iteration_id
    form.estimate_hours = wi.estimate_hours ?? undefined
    form.story_point = wi.story_point ?? null
    form.acceptance_criteria = wi.acceptance_criteria ?? ''
    form.dod_checklist = (wi.dod_checklist ?? []).map((it) => ({ ...it }))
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

async function onPickFile(e: Event) {
  if (!props.editingId) return
  const input = e.target as HTMLInputElement
  const file = input.files?.[0]
  if (!file) return
  uploading.value = true
  try {
    await uploadAttachment('work_item', props.editingId, file)
    toast.success(`已上传 ${file.name}`)
    await refreshAttachments(props.editingId)
  } finally {
    uploading.value = false
    input.value = ''
  }
}

async function onDeleteAttachment(a: Attachment) {
  if (!(await confirmDialog({ message: `确认删除附件「${a.filename}」？`, type: 'danger' }))) return
  await deleteAttachment(a.id)
  toast.success('已删除附件')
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
      if (props.editingId != null) loadEdit(props.editingId)
      else reset()
    }
  },
)

const unfinishedDodItems = computed(() =>
  form.dod_checklist.filter((it) => !it.checked).map((it) => it.text),
)

async function onSubmit() {
  if (!store.current) return
  if (form.title.trim().length === 0) {
    toast.warning('请填写标题')
    return
  }
  // 前端 DoD 拦截：把状态改成 done 时必须勾完
  if (isEdit.value && form.status === 'done' && unfinishedDodItems.value.length > 0) {
    const ok = await confirmDialog({
      message:
        `DoD 还有 ${unfinishedDodItems.value.length} 项未完成：\n· ` +
        unfinishedDodItems.value.join('\n· ') +
        `\n\n是否继续标记为已完成？（后端会拒绝）`,
      type: 'warning',
    })
    if (!ok) return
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
        story_point: form.story_point,
        acceptance_criteria: form.acceptance_criteria || null,
        dod_checklist: form.dod_checklist,
        start_date: form.start_date || null,
        due_date: form.due_date || null,
        status: form.status,
        extras,
      })
      toast.success('已保存')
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
        story_point: form.story_point ?? undefined,
        acceptance_criteria: form.acceptance_criteria || undefined,
        start_date: form.start_date || undefined,
        due_date: form.due_date || undefined,
        extras,
      })
      toast.success(`已创建 ${created.key}`)
      emit('saved', created)
    }
    emit('update:modelValue', false)
  } finally {
    submitting.value = false
  }
}

const STORY_POINT_OPTIONS: SelectOption[] = [
  { value: null as unknown as number, label: '未估算' },
  ...STORY_POINTS.map((p) => ({ value: p, label: String(p) })),
]

function toggleDodItem(item: DodChecklistItem) {
  item.checked = !item.checked
  item.checked_at = item.checked ? new Date().toISOString() : null
  item.checked_by = item.checked ? auth.user?.id ?? null : null
}

const TYPE_OPTIONS: SelectOption[] = [
  { value: 'requirement', label: TYPE_META.requirement.label },
  { value: 'task',        label: TYPE_META.task.label },
  { value: 'bug',         label: TYPE_META.bug.label },
]
const PRIORITY_OPTIONS: SelectOption[] = (['p0', 'p1', 'p2', 'p3'] as WorkItemPriority[]).map(
  (p) => ({ value: p, label: PRIORITY_META[p].label }),
)
const STATUS_OPTIONS: SelectOption[] = [
  { value: 'backlog',   label: '待办' },
  { value: 'doing',     label: '进行中' },
  { value: 'reviewing', label: '待评审' },
  { value: 'done',      label: '已完成' },
]
const SEVERITY_OPTIONS: SelectOption[] = ['blocker', 'critical', 'major', 'minor', 'trivial'].map(
  (s) => ({ value: s, label: s }),
)
const ASSIGNEE_OPTIONS = computed<SelectOption[]>(() =>
  store.members.map((m) => ({ value: m.user_id, label: `${m.display_name} @${m.username}` })),
)
const ITERATION_OPTIONS = computed<SelectOption[]>(() =>
  store.iterations.map((it) => ({ value: it.id, label: `${it.name} (${it.status})` })),
)

function openInNewTab() {
  if (!props.editingId) return
  window.open(`/work-items/${props.editingId}`, '_blank')
}

const isFullscreen = ref(false)
const drawerSize = computed(() => (isFullscreen.value ? '100%' : 760))

watch(
  () => props.modelValue,
  (v) => {
    if (v) isFullscreen.value = !!props.embedded
  },
  { immediate: true },
)

function toggleFullscreen() {
  isFullscreen.value = !isFullscreen.value
}

function onClose() {
  emit('update:modelValue', false)
}

const openProxy = computed({
  get: () => props.modelValue,
  set: (v: boolean) => emit('update:modelValue', v),
})
</script>

<template>
  <UiDrawer
    v-model:open="openProxy"
    :size="drawerSize"
    :title="isEdit ? '编辑工作项' : '新建工作项'"
  >
    <!-- ============ 头部 ============ -->
    <div
      class="sticky top-0 z-[5] flex flex-col gap-2.5 px-5 py-3.5 bg-[var(--color-surface)] border-b border-[var(--color-border)]"
      :class="isFullscreen && 'is-fullscreen-pad'"
    >
      <div class="flex items-center justify-between gap-3">
        <div class="flex items-center gap-2.5 min-w-0">
          <span
            v-if="isEdit"
            class="inline-block font-mono text-[13px] font-bold bg-[var(--color-primary)] text-white px-2.5 py-[3px] rounded-md tracking-wider"
          >
            {{ currentKey || `#${editingId}` }}
          </span>
          <span class="text-[13px] text-[var(--color-text-muted)] font-medium">
            {{ isEdit ? '编辑工作项' : '新建工作项' }}
          </span>
        </div>
        <div class="flex items-center gap-0.5">
          <button
            type="button"
            class="w-8 h-8 inline-flex items-center justify-center rounded-md transition-colors cursor-pointer text-[var(--color-text-muted)] hover:bg-[var(--color-surface-soft)] hover:text-[var(--color-text)]"
            :class="isFullscreen && '!bg-[var(--color-primary-soft)] !text-[var(--color-primary)]'"
            :title="isFullscreen ? '退出全屏' : '全屏展开'"
            @click="toggleFullscreen"
          >
            <component :is="isFullscreen ? Minimize2 : Maximize2" :size="14" />
          </button>
          <button
            v-if="isEdit && editingId && !embedded"
            type="button"
            class="w-8 h-8 inline-flex items-center justify-center rounded-md transition-colors cursor-pointer text-[var(--color-text-muted)] hover:bg-[var(--color-surface-soft)] hover:text-[var(--color-text)]"
            title="在新标签页打开"
            @click="openInNewTab"
          >
            <ExternalLink :size="14" />
          </button>
          <button
            v-if="!embedded"
            type="button"
            class="w-8 h-8 inline-flex items-center justify-center rounded-md transition-colors cursor-pointer text-[var(--color-text-muted)] hover:bg-[var(--color-danger-soft)] hover:text-[var(--color-danger)]"
            title="关闭"
            @click="onClose"
          >
            <X :size="14" />
          </button>
        </div>
      </div>

      <h2 v-if="isEdit && form.title" class="m-0 text-xl font-bold text-[var(--color-text)] leading-snug">
        {{ form.title }}
      </h2>

      <div v-if="isEdit" class="flex items-center gap-1.5 flex-wrap">
        <span
          class="inline-flex items-center gap-1 text-xs font-semibold px-2.5 py-[3px] rounded-full border"
          :style="{
            background: TYPE_META[form.type].color + '22',
            color: TYPE_META[form.type].color,
            borderColor: TYPE_META[form.type].color + '44',
          }"
        >{{ TYPE_META[form.type].label }}</span>
        <span
          class="inline-flex items-center gap-1 text-xs font-semibold px-2.5 py-[3px] rounded-full"
          :style="{
            background: STATUS_META[form.status].color + '22',
            color: STATUS_META[form.status].color,
          }"
        >{{ STATUS_META[form.status].label }}</span>
        <span
          class="inline-flex items-center gap-1 text-xs font-semibold px-2.5 py-[3px] rounded-full border bg-transparent"
          :style="{
            color: PRIORITY_META[form.priority].color,
            borderColor: PRIORITY_META[form.priority].color + '88',
          }"
        >{{ PRIORITY_META[form.priority].label }}</span>
      </div>
    </div>

    <!-- ============ 内容 ============ -->
    <div
      class="flex-1 overflow-y-auto px-5 py-4"
      :class="isFullscreen && 'is-fullscreen-pad'"
    >
      <div v-if="loading" class="inline-flex items-center gap-1.5 text-sm text-[var(--color-text-muted)] mb-3">
        <Loader2 :size="14" class="animate-spin" />加载中…
      </div>

      <div
        :class="isFullscreen ? 'mx-auto max-w-[880px] w-full' : ''"
      >
        <form class="flex flex-col gap-4" @submit.prevent="onSubmit">
          <div class="grid grid-cols-3 gap-3">
            <div>
              <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">类型</label>
              <UiSelect v-model="form.type" :options="TYPE_OPTIONS" :disabled="isEdit" />
            </div>
            <div>
              <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">优先级</label>
              <UiSelect v-model="form.priority" :options="PRIORITY_OPTIONS" />
            </div>
            <div v-if="isEdit">
              <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">状态</label>
              <UiSelect v-model="form.status" :options="STATUS_OPTIONS" />
            </div>
          </div>

          <div>
            <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
              标题 <span class="text-[var(--color-danger)]">*</span>
            </label>
            <UiInput v-model="form.title" placeholder="一句话描述要做什么" maxlength="200" />
          </div>

          <div>
            <div class="flex items-center justify-between mb-1.5">
              <label class="block text-xs font-semibold text-[var(--color-text-soft)]">
                描述（Markdown）
              </label>
              <button
                v-if="form.type === 'requirement'"
                type="button"
                class="text-[11px] text-[var(--color-primary)] hover:underline"
                @click="insertUserStoryTemplate"
              >
                插入用户故事模板
              </button>
            </div>
            <UiTextarea v-model="form.description" :rows="4" maxlength="5000" />
          </div>

          <div v-if="form.type !== 'bug'">
            <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
              验收标准（Given-When-Then，Markdown）
            </label>
            <UiTextarea
              v-model="form.acceptance_criteria"
              :rows="3"
              placeholder="- Given 用户未登录\n  When 访问首页\n  Then 重定向到 /login"
              maxlength="2000"
            />
          </div>

          <div class="grid grid-cols-2 gap-3">
            <div>
              <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">经办人</label>
              <UiSelect v-model="form.assignee_id" :options="ASSIGNEE_OPTIONS" placeholder="选择项目成员" clearable />
            </div>
            <div>
              <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">归属迭代</label>
              <UiSelect v-model="form.iteration_id" :options="ITERATION_OPTIONS" placeholder="未排迭代" clearable />
            </div>
          </div>

          <div class="grid grid-cols-4 gap-3">
            <div v-if="form.type !== 'bug'">
              <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
                故事点
                <span class="text-[var(--color-text-faint)] font-normal">（斐波那契）</span>
              </label>
              <UiSelect
                :model-value="form.story_point"
                :options="STORY_POINT_OPTIONS"
                placeholder="未估算"
                @update:model-value="(v: string | number | null) => (form.story_point = v == null || v === '' ? null : Number(v))"
              />
            </div>
            <div>
              <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">预估工时（h）</label>
              <UiInput
                :model-value="form.estimate_hours == null ? '' : String(form.estimate_hours)"
                type="number"
                @update:model-value="(v: string) => (form.estimate_hours = v === '' ? undefined : Number(v))"
              />
            </div>
            <div>
              <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">开始日期</label>
              <UiInput v-model="form.start_date" type="date" />
            </div>
            <div>
              <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">截止日期</label>
              <UiInput v-model="form.due_date" type="date" />
            </div>
          </div>

          <template v-if="form.type === 'bug'">
            <div class="flex items-center gap-3 mt-1">
              <div class="h-px flex-1 bg-[var(--color-border)]" />
              <span class="text-xs font-semibold text-[var(--color-text-muted)]">Bug 专属</span>
              <div class="h-px flex-1 bg-[var(--color-border)]" />
            </div>
            <div>
              <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">严重度</label>
              <UiSelect v-model="form.severity" :options="SEVERITY_OPTIONS" clearable />
            </div>
            <div>
              <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">复现步骤</label>
              <UiTextarea v-model="form.reproduce_steps" :rows="3" placeholder="1. ... 2. ... 期望: ... 实际: ..." />
            </div>
          </template>

          <template v-if="isEdit && form.dod_checklist.length > 0">
            <div class="flex items-center gap-3 mt-1">
              <div class="h-px flex-1 bg-[var(--color-border)]" />
              <span class="text-xs font-semibold text-[var(--color-text-muted)]">
                DoD 检查清单
                <span class="ml-1 text-[var(--color-text-faint)] font-normal">
                  ({{ form.dod_checklist.filter((d) => d.checked).length }}/{{ form.dod_checklist.length }})
                </span>
              </span>
              <div class="h-px flex-1 bg-[var(--color-border)]" />
            </div>
            <div class="flex flex-col gap-1.5 px-3 py-2.5 rounded-lg bg-[var(--color-surface-soft)] border border-[var(--color-border)]">
              <label
                v-for="item in form.dod_checklist"
                :key="item.id"
                class="flex items-start gap-2.5 px-1.5 py-1 rounded cursor-pointer hover:bg-[var(--color-surface)]"
              >
                <input
                  type="checkbox"
                  class="mt-1 cursor-pointer"
                  :checked="item.checked"
                  @change="toggleDodItem(item)"
                />
                <span
                  class="flex-1 text-sm leading-snug"
                  :class="item.checked ? 'line-through text-[var(--color-text-muted)]' : 'text-[var(--color-text)]'"
                >
                  {{ item.text }}
                </span>
              </label>
            </div>
          </template>

          <template v-if="isEdit">
            <div class="flex items-center gap-3 mt-1">
              <div class="h-px flex-1 bg-[var(--color-border)]" />
              <span class="text-xs font-semibold text-[var(--color-text-muted)]">附件</span>
              <div class="h-px flex-1 bg-[var(--color-border)]" />
            </div>

            <div class="flex flex-col gap-2.5">
              <div
                v-if="attachmentsLoading"
                class="inline-flex items-center gap-1.5 text-xs text-[var(--color-text-muted)]"
              >
                <Loader2 :size="12" class="animate-spin" />加载附件…
              </div>
              <div
                v-else-if="attachments.length === 0"
                class="flex items-center justify-center gap-2 px-3 py-3.5 rounded-lg border border-dashed border-[var(--color-border)] bg-[var(--color-surface-soft)] text-sm text-[var(--color-text-faint)]"
              >
                <span class="opacity-70">📎</span>
                <span>还没有附件</span>
              </div>
              <div v-else class="flex flex-col gap-1.5 max-h-[200px] overflow-y-auto">
                <div
                  v-for="a in attachments"
                  :key="a.id"
                  class="flex items-center justify-between gap-2 px-2.5 py-2 rounded-md border border-[var(--color-border)] bg-[var(--color-surface-soft)]"
                >
                  <div class="flex-1 min-w-0">
                    <div class="font-medium truncate text-sm text-[var(--color-text)]">{{ a.filename }}</div>
                    <div class="text-xs text-[var(--color-text-muted)]">
                      {{ a.mime }} · {{ humanSize(a.size_bytes) }} · 上传于
                      {{ new Date(a.created_at).toLocaleString() }}
                    </div>
                  </div>
                  <div class="flex gap-1 shrink-0">
                    <button
                      type="button"
                      class="inline-flex items-center gap-1 px-2 py-1 rounded text-xs text-[var(--color-text-muted)] hover:text-[var(--color-primary)] hover:bg-[var(--color-surface)]"
                      @click="downloadAttachment(a.id, a.filename)"
                    >
                      <Download :size="12" /> 下载
                    </button>
                    <button
                      v-if="canDeleteAttachment(a)"
                      type="button"
                      class="inline-flex items-center gap-1 px-2 py-1 rounded text-xs text-[var(--color-text-muted)] hover:text-[var(--color-danger)] hover:bg-[var(--color-surface)]"
                      @click="onDeleteAttachment(a)"
                    >
                      <Trash2 :size="12" /> 删除
                    </button>
                  </div>
                </div>
              </div>

              <label
                class="inline-flex items-center justify-center gap-1.5 self-start px-3 py-1.5 text-xs rounded-md cursor-pointer
                       bg-[var(--color-surface)] border border-dashed border-[var(--color-border-strong)] text-[var(--color-text-soft)]
                       hover:border-[var(--color-primary)] hover:text-[var(--color-primary)]"
                :class="uploading && 'opacity-60 cursor-not-allowed'"
              >
                <UploadCloud :size="13" />
                <span>{{ uploading ? '上传中…' : '添加附件' }}</span>
                <span class="text-[10px] text-[var(--color-text-faint)] ml-1">单个文件 ≤ 20MB</span>
                <input type="file" class="hidden" :disabled="uploading" @change="onPickFile" />
              </label>
            </div>
          </template>
        </form>

        <WorkItemLinksSection v-if="isEdit && editingId" :work-item-id="editingId" class="mt-5" />
        <CommentSection v-if="isEdit && editingId" target-type="work_item" :target-id="editingId" class="mt-5" />
      </div>
    </div>

    <!-- ============ 底部 ============ -->
    <div
      class="flex justify-end items-center gap-2 px-5 py-3 border-t border-[var(--color-border)] bg-[var(--color-surface)]"
      :class="isFullscreen && 'is-fullscreen-pad'"
    >
      <UiButton variant="secondary" @click="emit('update:modelValue', false)">取消</UiButton>
      <UiButton variant="primary" :loading="submitting" @click="onSubmit">
        {{ isEdit ? '保存' : '创建' }}
      </UiButton>
    </div>
  </UiDrawer>
</template>

<style scoped>
.is-fullscreen-pad {
  padding-left: max(20px, calc((100vw - 880px) / 2));
  padding-right: max(20px, calc((100vw - 880px) / 2));
}
</style>
