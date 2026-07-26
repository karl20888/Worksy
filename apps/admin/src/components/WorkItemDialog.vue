<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue'
import { RouterLink, useRoute } from 'vue-router'
import { toast, confirmDialog } from '@/ui'
import {
  Download,
  ExternalLink,
  Link2,
  Loader2,
  Maximize2,
  Minimize2,
  Plus,
  Sparkles,
  Trash2,
  UploadCloud,
  X,
} from 'lucide-vue-next'
import { streamWorkItemDraft, type DraftResult } from '@/api/ai'

import RichEditor from '@/components/rich/RichEditor.vue'
import { useProjectStore } from '@/stores/project'
import { useAuthStore } from '@/stores/auth'
import {
  createWorkItem,
  getWorkItem,
  listWorkItems,
  updateWorkItem,
  PRIORITY_META,
  STATUS_META,
  STORY_POINTS,
  TYPE_META,
  BUG_STATUS_META,
  REVIEW_STATUS_META,
  getBugExtras,
  submitReview,
  approveReview,
  type BugAction,
  type BugExtras,
  type BugStatus,
  type DodChecklistItem,
  type ReviewStatus,
  type WorkItem,
  type WorkItemPriority,
  type WorkItemStatus,
  type WorkItemType,
} from '@/api/workItems'
import { getTestCase, type TestCase } from '@/api/testCases'
import { BugTransitionDialog } from '@/components/test'
import BreakdownDialog from '@/views/project/BreakdownDialog.vue'
import {
  deleteAttachment,
  downloadAttachment,
  humanSize,
  listAttachments,
  uploadAttachment,
  type Attachment,
} from '@/api/attachments'
import CommentSection from '@/components/CommentSection.vue'
import ReferenceBacklinks from '@/components/ReferenceBacklinks.vue'
import WorkItemLinksSection from '@/components/WorkItemLinksSection.vue'
import { DrawingLinkPanel } from '@/components/drawing'
import WorkItemLinkedCommits from '@/components/WorkItemLinkedCommits.vue'
import { UiButton, UiDateRange, UiDrawer, UiInput, UiSelect, UiTextarea, type SelectOption } from '@/ui'

const props = defineProps<{
  modelValue: boolean
  defaultType?: WorkItemType
  defaultIterationId?: number | null
  defaultStatus?: WorkItemStatus
  editingId?: number | null
  /** 新建时挂到这个父工作项下 */
  parentId?: number | null
  /** 新建 Bug 时预填的源头测试用例 id */
  defaultOriginTestCaseId?: number | null
  embedded?: boolean
}>()
const emit = defineEmits<{
  (e: 'update:modelValue', v: boolean): void
  (e: 'saved', item: WorkItem): void
  /** Drawer 内层级穿透：请求父组件把 editingId 切换到目标 id */
  (e: 'navigate', id: number): void
  /** 请求父组件以 parentId 在 Drawer 内切换到"新建子项"模式 */
  (e: 'createChild', parentId: number, defaultType?: WorkItemType): void
}>()

const store = useProjectStore()
const auth = useAuthStore()
const route = useRoute()
const loading = ref(false)
const submitting = ref(false)
const isEdit = computed(() => props.editingId != null)

const attachments = ref<Attachment[]>([])
const attachmentsLoading = ref(false)
const uploading = ref(false)

const bugExtras = ref<BugExtras | null>(null)
const showBugTransition = ref(false)
const bugTransitionAction = ref<BugAction | null>(null)

/** 当前编辑的 WorkItem 快照（用于读 review_status / 后续可能扩展的字段） */
const loadedWi = ref<WorkItem | null>(null)

const currentReviewStatus = computed<ReviewStatus | null>(
  () => (loadedWi.value?.review_status as ReviewStatus | null) ?? null,
)

async function onSubmitReview() {
  if (!props.editingId) return
  try {
    const r = await submitReview(props.editingId)
    toast.success('已提交审核')
    if (loadedWi.value) loadedWi.value.review_status = r.review_status
  } catch {
    toast.error('提交审核失败')
  }
}

async function onApproveReview() {
  if (!props.editingId) return
  try {
    const r = await approveReview(props.editingId)
    toast.success('已审核通过')
    if (loadedWi.value) loadedWi.value.review_status = r.review_status
  } catch {
    toast.error('审核失败(可能权限不足,仅 owner/pm 可批准)')
  }
}

const form = reactive({
  type: 'task' as WorkItemType,
  title: '',
  description: '',
  priority: 'p2' as WorkItemPriority,
  assignee_id: null as number | null,
  iteration_id: null as number | null,
  parent_id: null as number | null,
  estimate_hours: undefined as number | undefined,
  story_point: null as number | null,
  acceptance_criteria: '' as string,
  dod_checklist: [] as DodChecklistItem[],
  start_date: '' as string,
  due_date: '' as string,
  status: 'backlog' as WorkItemStatus,
  severity: '' as string,
  reproduce_steps: '' as string,
  // Bug 结构化字段
  environment: '' as string,
  affected_version: '' as string,
  fixed_version: '' as string,
  reproduction_rate: '' as string,
  device: '' as string,
  os: '' as string,
  browser: '' as string,
  origin_test_case_id: null as number | null,
})

const aiInput = ref('')
const aiPreview = ref('')
const aiLoading = ref(false)

/** AI 起草会整片改写表单，留一份改前快照才有"后悔药" */
type DraftSnapshot = Pick<
  typeof form,
  'type' | 'title' | 'description' | 'priority' | 'acceptance_criteria' | 'story_point' | 'severity' | 'reproduce_steps'
>
const draftSnapshot = ref<DraftSnapshot | null>(null)

/** 富文本存的是 HTML，去标签去空白后再判空；与模板一致视同"没动过" */
function hasUserContent(value: string, template = ''): boolean {
  const norm = (s: string) => s.replace(/<[^>]*>/g, '').replace(/&nbsp;/g, ' ').replace(/\s+/g, '')
  const v = norm(value)
  return v.length > 0 && v !== norm(template)
}

/** 返回是否真的落笔（用户在二次确认里点了取消就不落） */
async function applyDraft(d: DraftResult): Promise<boolean> {
  const willOverwrite =
    (!!d.description && hasUserContent(form.description, USER_STORY_TEMPLATE)) ||
    (!!d.acceptance_criteria && hasUserContent(form.acceptance_criteria, AC_TEMPLATE))
  if (willOverwrite) {
    const ok = await confirmDialog({
      title: 'AI 草稿会覆盖已填内容',
      message: '描述 / 验收标准里已经有你写的内容，套用草稿会替换掉它们。\n（覆盖后仍可点「撤销本次覆盖」还原）\n\n继续吗？',
      type: 'warning',
      confirmText: '覆盖',
    })
    if (!ok) return false
  }

  draftSnapshot.value = {
    type: form.type,
    title: form.title,
    description: form.description,
    priority: form.priority,
    acceptance_criteria: form.acceptance_criteria,
    story_point: form.story_point,
    severity: form.severity,
    reproduce_steps: form.reproduce_steps,
  }

  if (d.type && ['story', 'task', 'bug'].includes(d.type)) form.type = d.type as WorkItemType
  if (d.title) form.title = d.title
  // 模型没给的字段一律不动：拿 undefined 去清空用户手打的内容是纯粹的破坏
  if (d.description) form.description = d.description
  if (d.priority && ['p0', 'p1', 'p2', 'p3'].includes(d.priority)) form.priority = d.priority as WorkItemPriority
  if (d.acceptance_criteria) form.acceptance_criteria = d.acceptance_criteria
  if (d.story_point != null) {
    const sp = Number(d.story_point)
    if ([1, 2, 3, 5, 8, 13, 21].includes(sp)) form.story_point = sp
  }
  if (d.type === 'bug' && d.extras) {
    if (d.extras.severity) form.severity = d.extras.severity
    if (d.extras.reproduce_steps) form.reproduce_steps = d.extras.reproduce_steps
  }
  return true
}

function undoDraft() {
  if (!draftSnapshot.value) return
  Object.assign(form, draftSnapshot.value)
  draftSnapshot.value = null
  toast.success('已还原到 AI 起草前')
}

async function onAiDraft() {
  const input = aiInput.value.trim()
  if (!input) { toast.warning('先用一句话描述你想做什么'); return }
  const projectId = Number(route.params.id)
  aiLoading.value = true
  aiPreview.value = ''
  try {
    await streamWorkItemDraft(
      { input, project_id: projectId, type: form.type },
      {
        onDelta: (t) => { aiPreview.value += t },
        onResult: (d) => {
          void applyDraft(d).then((applied) => {
            if (applied) toast.success('已生成草稿，请审阅后保存')
          })
        },
        onError: (m) => toast.error(`起草失败：${m}`),
      },
    )
  } finally {
    aiLoading.value = false
  }
}

/** 源自测试用例（仅当 form.origin_test_case_id 非空时加载） */
const originTc = ref<TestCase | null>(null)
const originTcLoading = ref(false)

async function loadBugInfo() {
  if (!props.editingId || form.type !== 'bug') {
    bugExtras.value = null
    return
  }
  try {
    bugExtras.value = await getBugExtras(props.editingId)
  } catch {
    bugExtras.value = null
  }
}

const bugActions = computed<BugAction[]>(() => {
  const s = bugExtras.value?.bug_status as BugStatus | null | undefined
  if (!s || s === 'open') return ['assign']
  if (s === 'in_progress') return ['fix']
  if (s === 'fixed') return ['verify', 'reopen']
  if (s === 'verified') return ['close', 'reopen']
  if (s === 'closed') return ['reopen']
  return []
})

const ACTION_LABELS: Record<BugAction, string> = {
  assign: '指派',
  fix: '标记修复',
  verify: '验证',
  close: '关闭',
  reopen: '重启',
}

function openBugTransition(action: BugAction) {
  bugTransitionAction.value = action
  showBugTransition.value = true
}

function onBugTransitioned() {
  toast.success('Bug 状态已更新')
  loadBugInfo()
}

/** 当前选中父项的快照（仅展示用，新建时根据 props.parentId 读取） */
const parentSnapshot = ref<WorkItem | null>(null)

/** Story 编辑模式下：直接子任务 / 子 Bug 列表 */
const storyChildren = ref<WorkItem[]>([])
const storyChildrenLoading = ref(false)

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

async function reset() {
  form.title = ''
  form.description = ''
  form.priority = 'p2'
  form.assignee_id = null
  form.iteration_id = props.defaultIterationId ?? store.selectedIterationId
  form.parent_id = props.parentId ?? null
  form.estimate_hours = undefined
  form.story_point = null
  form.acceptance_criteria = ''
  form.dod_checklist = []
  form.start_date = ''
  form.due_date = ''
  form.status = props.defaultStatus ?? 'backlog'
  form.severity = ''
  form.reproduce_steps = ''
  form.environment = ''
  form.affected_version = ''
  form.fixed_version = ''
  form.reproduction_rate = ''
  form.device = ''
  form.os = ''
  form.browser = ''
  form.origin_test_case_id = props.defaultOriginTestCaseId ?? null
  attachments.value = []
  bugExtras.value = null
  parentSnapshot.value = null
  loadedWi.value = null
  aiInput.value = ''
  aiPreview.value = ''
  draftSnapshot.value = null

  // 根据父类型推断默认创建类型：story → task；否则跟随 defaultType / 'task'
  let defaultType: WorkItemType = props.defaultType ?? 'task'
  if (props.parentId) {
    try {
      const parent = await getWorkItem(props.parentId)
      parentSnapshot.value = parent
      if (parent.type === 'story') defaultType = 'task'
    } catch {
      /* 拉父失败就走 fallback */
    }
  }
  form.type = defaultType

  // 新建需求时预填用户故事模板
  if (form.type === 'story') {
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
  parentSnapshot.value = null
  storyChildren.value = []
  loadedWi.value = null
  try {
    const wi = await getWorkItem(id)
    loadedWi.value = wi
    currentKey.value = wi.key
    form.type = wi.type
    form.title = wi.title
    form.description = wi.description ?? ''
    form.priority = wi.priority
    form.assignee_id = wi.assignee_id
    form.iteration_id = wi.iteration_id
    form.parent_id = wi.parent_id
    form.estimate_hours = wi.estimate_hours ?? undefined
    form.story_point = wi.story_point ?? null
    form.acceptance_criteria = wi.acceptance_criteria ?? ''
    form.dod_checklist = (wi.dod_checklist ?? []).map((it) => ({ ...it }))
    form.start_date = wi.start_date ?? ''
    form.due_date = wi.due_date ?? ''
    form.status = wi.status
    form.severity = (wi.extras as { severity?: string })?.severity ?? ''
    form.reproduce_steps = (wi.extras as { reproduce_steps?: string })?.reproduce_steps ?? ''
    const ex = (wi.extras ?? {}) as Record<string, unknown>
    form.environment = (ex.environment as string) ?? ''
    form.affected_version = (ex.affected_version as string) ?? ''
    form.fixed_version = (ex.fixed_version as string) ?? ''
    form.reproduction_rate = (ex.reproduction_rate as string) ?? ''
    form.device = (ex.device as string) ?? ''
    form.os = (ex.os as string) ?? ''
    form.browser = (ex.browser as string) ?? ''
    form.origin_test_case_id = wi.origin_test_case_id ?? null
    if (wi.parent_id) {
      try {
        parentSnapshot.value = await getWorkItem(wi.parent_id)
      } catch {
        /* 父不可见或被删，忽略 */
      }
    }
  } finally {
    loading.value = false
  }
  await refreshAttachments(id)
  if (loadedWi.value && loadedWi.value.type === 'story') {
    await loadStoryChildren(loadedWi.value.id, loadedWi.value.project_id)
  }
  await loadBugInfo()
}

/** 拉某 Story 的直接子 task / bug */
async function loadStoryChildren(storyId: number, projectId: number) {
  storyChildrenLoading.value = true
  try {
    storyChildren.value = await listWorkItems(projectId, { parent_id: storyId })
    storyChildren.value.sort((a, b) => {
      // task 在前 bug 在后；同类按 key 升序
      const ord = { task: 0, bug: 1 } as Record<string, number>
      return (ord[a.type] ?? 9) - (ord[b.type] ?? 9) || a.id - b.id
    })
  } finally {
    storyChildrenLoading.value = false
  }
}

/** Story 子任务/Bug 行点击 → 切到该任务/Bug 详情 */
function navigateToStory(storyId: number) {
  emit('navigate', storyId)
}

/** Story 内部点击"新建任务" / "新建 Bug" */
function createChildTask() {
  if (props.editingId != null) emit('createChild', props.editingId, 'task')
}
function createChildBug() {
  if (props.editingId != null) emit('createChild', props.editingId, 'bug')
}

/** AI 拆解面板（编辑 Story 时由子项区入口打开） */
const breakdownOpen = ref(false)
async function onBreakdownCreated() {
  breakdownOpen.value = false
  if (loadedWi.value) {
    await loadStoryChildren(loadedWi.value.id, loadedWi.value.project_id)
  }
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
  [() => props.modelValue, () => props.editingId, () => props.parentId],
  ([open, id, pid], [oldOpen, oldId, oldPid]) => {
    if (!open) return
    if (id != null) {
      // 进入编辑模式：id 变化或刚打开时 load
      if (id !== oldId || !oldOpen) loadEdit(id)
    } else {
      // 新建模式：刚打开、parentId 变化、或者从编辑切回新建时 reset
      if (!oldOpen || pid !== oldPid || oldId != null) reset()
    }
  },
)

watch(
  () => form.origin_test_case_id,
  async (id) => {
    if (!id) {
      originTc.value = null
      return
    }
    originTcLoading.value = true
    try {
      originTc.value = await getTestCase(id)
    } catch {
      originTc.value = null
    } finally {
      originTcLoading.value = false
    }
  },
  { immediate: true },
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
      if (form.environment) extras.environment = form.environment
      if (form.affected_version) extras.affected_version = form.affected_version
      if (form.fixed_version) extras.fixed_version = form.fixed_version
      if (form.reproduction_rate) extras.reproduction_rate = form.reproduction_rate
      if (form.device) extras.device = form.device
      if (form.os) extras.os = form.os
      if (form.browser) extras.browser = form.browser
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
        origin_test_case_id: form.origin_test_case_id,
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
        parent_id: form.parent_id,
        estimate_hours: form.estimate_hours,
        story_point: form.story_point ?? undefined,
        acceptance_criteria: form.acceptance_criteria || undefined,
        start_date: form.start_date || undefined,
        due_date: form.due_date || undefined,
        extras,
        origin_test_case_id: form.origin_test_case_id,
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

/** 抽屉标题按类型动态化："新建迭代" / "编辑需求" / "编辑任务" / "编辑 Bug" */
const drawerTitle = computed(() => {
  const label = TYPE_META[form.type]?.label ?? '工作项'
  return `${isEdit.value ? '编辑' : '新建'}${label}`
})

function toggleDodItem(item: DodChecklistItem) {
  item.checked = !item.checked
  item.checked_at = item.checked ? new Date().toISOString() : null
  item.checked_by = item.checked ? auth.user?.id ?? null : null
}

const TYPE_OPTIONS: SelectOption[] = [
  { value: 'story', label: TYPE_META.story.label },
  { value: 'task',  label: TYPE_META.task.label },
  { value: 'bug',   label: TYPE_META.bug.label },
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
const ENVIRONMENT_OPTIONS: SelectOption[] = [
  { value: '', label: '(未指定)' },
  { value: 'prod', label: '生产' },
  { value: 'staging', label: '预发' },
  { value: 'dev', label: '开发' },
]
const REPRO_RATE_OPTIONS: SelectOption[] = [
  { value: '', label: '(未指定)' },
  { value: 'always', label: '总是' },
  { value: 'often', label: '经常' },
  { value: 'sometimes', label: '偶尔' },
  { value: 'rare', label: '罕见' },
]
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

async function copyLink() {
  if (!props.editingId) return
  const url = `${window.location.origin}/work-items/${props.editingId}`
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(url)
    } else {
      const ta = document.createElement('textarea')
      ta.value = url
      ta.style.position = 'fixed'
      ta.style.opacity = '0'
      document.body.appendChild(ta)
      ta.select()
      document.execCommand('copy')
      document.body.removeChild(ta)
    }
    toast.success('链接已复制')
  } catch {
    toast.error('复制失败，请手动复制地址栏链接')
  }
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
    :title="drawerTitle"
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
            {{ drawerTitle }}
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
            v-if="isEdit && editingId"
            type="button"
            class="w-8 h-8 inline-flex items-center justify-center rounded-md transition-colors cursor-pointer text-[var(--color-text-muted)] hover:bg-[var(--color-surface-soft)] hover:text-[var(--color-text)]"
            title="复制链接"
            @click="copyLink"
          >
            <Link2 :size="14" />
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
          <!-- 父项展示（编辑：显示当前父；新建带 parent_id：显示要挂的目标） -->
          <div
            v-if="parentSnapshot"
            class="flex items-center gap-2 px-3 py-2 rounded-md border border-[var(--color-border)] bg-[var(--color-surface-soft)] text-sm"
          >
            <span class="text-xs text-[var(--color-text-muted)] shrink-0">挂到</span>
            <span
              class="inline-flex items-center gap-1 px-2 py-0.5 rounded text-[11px] font-semibold"
              :style="{
                background: TYPE_META[parentSnapshot.type].color + '22',
                color: TYPE_META[parentSnapshot.type].color,
              }"
            >
              {{ TYPE_META[parentSnapshot.type].label }}
            </span>
            <span class="font-mono text-xs text-[var(--color-text-soft)]">{{ parentSnapshot.key }}</span>
            <span class="truncate flex-1 text-[var(--color-text)]" :title="parentSnapshot.title">
              {{ parentSnapshot.title }}
            </span>
          </div>

          <div
            v-if="!isEdit"
            class="mb-4 rounded-md border border-[var(--color-border)] bg-[var(--color-surface-soft)] p-3 space-y-2"
          >
            <div class="flex items-center gap-2 text-sm font-medium text-[var(--color-text)]">
              <Sparkles :size="15" class="text-[var(--color-primary)]" /> AI 起草
            </div>
            <UiTextarea v-model="aiInput" :rows="2" placeholder="用一句话描述需求，AI 帮你补全标题/描述/验收标准…" />
            <div class="flex items-center justify-between">
              <span class="text-xs text-[var(--color-text-faint)]">生成后可自由修改再保存</span>
              <div class="flex items-center gap-2">
                <button
                  v-if="draftSnapshot"
                  type="button"
                  class="text-[11px] text-[var(--color-text-muted)] hover:text-[var(--color-danger)] hover:underline cursor-pointer"
                  @click="undoDraft"
                >
                  撤销本次覆盖
                </button>
                <UiButton size="sm" variant="primary" :loading="aiLoading" @click="onAiDraft">
                  <Sparkles :size="13" /> 生成草稿
                </UiButton>
              </div>
            </div>
            <div
              v-if="aiPreview"
              class="text-xs text-[var(--color-text-faint)] whitespace-pre-wrap border-t border-[var(--color-border)] pt-2"
            >{{ aiPreview }}</div>
          </div>

          <div class="grid gap-3 grid-cols-3">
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
                描述
              </label>
              <button
                v-if="form.type === 'story'"
                type="button"
                class="text-[11px] text-[var(--color-primary)] hover:underline"
                @click="insertUserStoryTemplate"
              >
                插入用户故事模板
              </button>
            </div>
            <RichEditor
              :model-value="form.description"
              placeholder="一句话之外，还可以加列表、表格、代码块…"
              min-height="240px"
              @update:model-value="(v: string) => (form.description = v)"
            />
          </div>

          <div v-if="form.type === 'story' || form.type === 'task'">
            <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
              验收标准
            </label>
            <RichEditor
              :model-value="form.acceptance_criteria"
              placeholder="什么样的结果可以算完成？"
              min-height="200px"
              @update:model-value="(v: string) => (form.acceptance_criteria = v)"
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

          <div class="grid grid-cols-2 gap-3">
            <div v-if="form.type === 'story' || form.type === 'task'">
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
            <div :class="form.type === 'bug' ? 'col-span-2' : ''">
              <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">预估工时（h）</label>
              <UiInput
                :model-value="form.estimate_hours == null ? '' : String(form.estimate_hours)"
                type="number"
                @update:model-value="(v: string) => (form.estimate_hours = v === '' ? undefined : Number(v))"
              />
            </div>
          </div>
          <div>
            <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">日期范围</label>
            <UiDateRange v-model:start="form.start_date" v-model:end="form.due_date" />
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


          <!-- Story 专属：评审区段 -->
          <section
            v-if="isEdit && form.type === 'story'"
            class="border-t border-[var(--color-border)] pt-4 mt-1"
          >
            <div class="flex items-center gap-2">
              <h4 class="text-sm font-medium m-0">评审</h4>
              <span
                v-if="currentReviewStatus"
                class="px-2 py-0.5 rounded text-xs"
                :class="REVIEW_STATUS_META[currentReviewStatus].color"
              >
                {{ REVIEW_STATUS_META[currentReviewStatus].label }}
              </span>
              <span v-else class="text-xs text-[var(--color-text-faint)]">未提交</span>

              <div class="flex-1" />

              <UiButton
                v-if="currentReviewStatus !== 'pending'"
                size="sm"
                variant="primary"
                @click="onSubmitReview"
              >
                {{ currentReviewStatus === 'approved' ? '重新提交' : '提交审核' }}
              </UiButton>
              <UiButton
                v-if="currentReviewStatus === 'pending'"
                size="sm"
                variant="primary"
                @click="onApproveReview"
              >
                标为已审
              </UiButton>
            </div>
          </section>

          <!-- Story 专属：子任务 / Bug 清单 -->
          <template v-if="isEdit && form.type === 'story'">
            <div class="flex items-center gap-3 mt-1">
              <div class="h-px flex-1 bg-[var(--color-border)]" />
              <span class="text-xs font-semibold text-[var(--color-text-muted)]">
                任务 / Bug
                <span class="ml-1 text-[var(--color-text-faint)] font-normal">
                  ({{ storyChildren.length }})
                </span>
              </span>
              <div class="h-px flex-1 bg-[var(--color-border)]" />
            </div>

            <div class="flex items-center justify-between gap-2">
              <p class="text-xs text-[var(--color-text-faint)] m-0">
                点击行进入对应任务 / Bug 详情
              </p>
              <div class="flex items-center gap-2">
                <button
                  type="button"
                  class="inline-flex items-center gap-1 px-2.5 py-1 rounded-md text-xs font-semibold
                         text-white cursor-pointer bg-violet-600 hover:bg-violet-700"
                  @click="breakdownOpen = true"
                >
                  <Sparkles :size="12" />
                  AI 拆解
                </button>
                <button
                  type="button"
                  class="inline-flex items-center gap-1 px-2.5 py-1 rounded-md text-xs font-semibold
                         text-white cursor-pointer hover:opacity-90"
                  :style="{ background: TYPE_META.task.color }"
                  @click="createChildTask"
                >
                  <Plus :size="12" />
                  任务
                </button>
                <button
                  type="button"
                  class="inline-flex items-center gap-1 px-2.5 py-1 rounded-md text-xs font-semibold
                         text-white cursor-pointer hover:opacity-90"
                  :style="{ background: TYPE_META.bug.color }"
                  @click="createChildBug"
                >
                  <Plus :size="12" />
                  Bug
                </button>
              </div>
            </div>

            <div
              v-if="storyChildrenLoading"
              class="inline-flex items-center gap-1.5 text-xs text-[var(--color-text-muted)]"
            >
              <Loader2 :size="12" class="animate-spin" />加载子项…
            </div>

            <div
              v-else-if="storyChildren.length === 0"
              class="flex items-center justify-center gap-2 px-3 py-6 rounded-lg border border-dashed border-[var(--color-border)] bg-[var(--color-surface-soft)] text-sm text-[var(--color-text-faint)]"
            >
              这个需求下还没有任务或 Bug，点上面的 + 任务 / + Bug 开始拆吧
            </div>

            <div v-else class="rounded-lg border border-[var(--color-border)] overflow-hidden">
              <table class="w-full text-sm border-collapse">
                <thead class="bg-[var(--color-surface-soft)]">
                  <tr class="text-left text-[11px] font-semibold text-[var(--color-text-muted)]">
                    <th class="px-3 py-2 w-[80px]">编号</th>
                    <th class="px-3 py-2 w-[60px]">类型</th>
                    <th class="px-3 py-2">标题</th>
                    <th class="px-3 py-2 w-[70px]">状态</th>
                    <th class="px-3 py-2 w-[60px]">P</th>
                    <th class="px-3 py-2 w-[110px]">经办人</th>
                  </tr>
                </thead>
                <tbody>
                  <tr
                    v-for="c in storyChildren"
                    :key="c.id"
                    class="border-t border-[var(--color-border)] cursor-pointer hover:bg-[var(--color-surface-soft)]"
                    @click="navigateToStory(c.id)"
                  >
                    <td class="px-3 py-2 font-mono text-[11px] text-[var(--color-text-soft)]">{{ c.key }}</td>
                    <td class="px-3 py-2">
                      <span
                        class="inline-flex items-center px-1.5 py-0.5 rounded text-[10px] font-semibold"
                        :style="{
                          background: TYPE_META[c.type].color + '22',
                          color: TYPE_META[c.type].color,
                        }"
                      >{{ TYPE_META[c.type].label }}</span>
                    </td>
                    <td class="px-3 py-2 truncate max-w-0 text-[var(--color-text)]" :title="c.title">{{ c.title }}</td>
                    <td class="px-3 py-2">
                      <span
                        class="inline-flex items-center px-1.5 py-0.5 rounded text-[10px] font-semibold"
                        :style="{
                          background: STATUS_META[c.status].color + '22',
                          color: STATUS_META[c.status].color,
                        }"
                      >{{ STATUS_META[c.status].label }}</span>
                    </td>
                    <td class="px-3 py-2">
                      <span
                        class="inline-flex items-center px-1.5 py-0.5 rounded text-[10px] font-bold text-white"
                        :style="{ background: PRIORITY_META[c.priority].color }"
                      >{{ PRIORITY_META[c.priority].label }}</span>
                    </td>
                    <td class="px-3 py-2 text-[var(--color-text-muted)] truncate">
                      {{ c.assignee_id != null ? (store.memberOf(c.assignee_id)?.display_name ?? '#' + c.assignee_id) : '未分配' }}
                    </td>
                  </tr>
                </tbody>
              </table>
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

        <!-- ============ Bug 状态机操作 ============ -->
        <section
          v-if="form.type === 'bug' && isEdit && bugExtras"
          class="border-t border-[var(--color-border)] pt-4 mt-5"
        >
          <div class="flex items-center gap-2 mb-3">
            <h4 class="text-sm font-medium m-0">Bug 状态</h4>
            <span
              class="px-2 py-0.5 rounded text-xs"
              :class="bugExtras.bug_status ? BUG_STATUS_META[bugExtras.bug_status].color : 'bg-zinc-200 text-zinc-700'"
            >
              {{ bugExtras.bug_status ? BUG_STATUS_META[bugExtras.bug_status].label : '(未初始化)' }}
            </span>
          </div>
          <div class="flex gap-2 flex-wrap">
            <UiButton
              v-for="act in bugActions"
              :key="act"
              :variant="act === 'reopen' ? 'secondary' : 'primary'"
              size="sm"
              @click="openBugTransition(act)"
            >
              {{ ACTION_LABELS[act] }}
            </UiButton>
          </div>
        </section>

        <!-- ============ Bug 结构化字段 ============ -->
        <section
          v-if="form.type === 'bug' && isEdit"
          class="border-t border-[var(--color-border)] pt-4 mt-5 space-y-3"
        >
          <h4 class="text-sm font-medium m-0">Bug 字段</h4>
          <div class="grid grid-cols-2 gap-3">
            <div>
              <label class="block text-xs text-[var(--color-text-muted)] mb-1">环境</label>
              <UiSelect v-model="form.environment" :options="ENVIRONMENT_OPTIONS" />
            </div>
            <div>
              <label class="block text-xs text-[var(--color-text-muted)] mb-1">复现概率</label>
              <UiSelect v-model="form.reproduction_rate" :options="REPRO_RATE_OPTIONS" />
            </div>
            <div>
              <label class="block text-xs text-[var(--color-text-muted)] mb-1">受影响版本</label>
              <UiInput v-model="form.affected_version" placeholder="e.g. 1.2.3" />
            </div>
            <div>
              <label class="block text-xs text-[var(--color-text-muted)] mb-1">修复版本</label>
              <UiInput v-model="form.fixed_version" placeholder="e.g. 1.2.4" />
            </div>
            <div>
              <label class="block text-xs text-[var(--color-text-muted)] mb-1">设备</label>
              <UiInput v-model="form.device" placeholder="e.g. iPhone 15" />
            </div>
            <div>
              <label class="block text-xs text-[var(--color-text-muted)] mb-1">操作系统</label>
              <UiInput v-model="form.os" placeholder="e.g. iOS 17" />
            </div>
            <div>
              <label class="block text-xs text-[var(--color-text-muted)] mb-1">浏览器</label>
              <UiInput v-model="form.browser" placeholder="e.g. Safari 17" />
            </div>
          </div>
        </section>

        <!-- ============ 源自测试用例 ============ -->
        <section
          v-if="form.type === 'bug' && form.origin_test_case_id"
          class="border-t border-[var(--color-border)] pt-4 mt-5"
        >
          <div class="flex items-center gap-2">
            <h4 class="text-sm font-medium m-0">源自测试用例</h4>
            <span v-if="originTcLoading" class="text-xs text-[var(--color-text-muted)]">加载中…</span>
            <RouterLink
              v-else-if="originTc"
              :to="{
                name: 'project-test-case-detail',
                params: { id: String(route.params.id), tcId: String(originTc.id) },
              }"
              class="text-sm font-mono px-2 py-0.5 rounded bg-[var(--color-primary-soft)] text-[var(--color-primary)] hover:underline"
            >
              {{ originTc.key }}
            </RouterLink>
            <span v-if="originTc" class="text-sm">{{ originTc.title }}</span>
          </div>
        </section>

        <WorkItemLinksSection v-if="isEdit && editingId" :work-item-id="editingId" class="mt-5" />

        <ReferenceBacklinks
          v-if="isEdit && editingId"
          target-type="work_item"
          :target-id="editingId"
          class="mt-5"
        />

        <DrawingLinkPanel
          v-if="isEdit && editingId"
          :project-id="Number(route.params.id)"
          target-type="work_item"
          :target-id="editingId"
          class="mt-5"
        />

        <WorkItemLinkedCommits
          v-if="isEdit && editingId"
          :work-item-id="editingId"
          class="mt-5"
        />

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

  <BugTransitionDialog
    v-model="showBugTransition"
    :bug-id="props.editingId ?? null"
    :action="bugTransitionAction"
    @transitioned="onBugTransitioned"
  />

  <BreakdownDialog
    v-if="props.editingId != null"
    v-model:open="breakdownOpen"
    :story-id="props.editingId"
    :story-title="form.title"
    @created="onBreakdownCreated"
  />
</template>

<style scoped>
.is-fullscreen-pad {
  padding-left: max(20px, calc((100vw - 880px) / 2));
  padding-right: max(20px, calc((100vw - 880px) / 2));
}
</style>
