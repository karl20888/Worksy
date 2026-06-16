<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import {
  ArrowLeft,
  CalendarDays,
  Check,
  ChevronRight,
  Clock,
  Download,
  Link2,
  Loader2,
  Paperclip,
  Save,
  Trash2,
  UploadCloud,
  X,
} from 'lucide-vue-next'
import {
  getWorkItem,
  updateWorkItem,
  PRIORITY_META,
  STATUS_META,
  TYPE_META,
  type WorkItem,
  type WorkItemPriority,
  type WorkItemStatus,
} from '@/api/workItems'
import {
  deleteAttachment,
  downloadAttachment,
  humanSize,
  listAttachments,
  uploadAttachment,
  type Attachment,
} from '@/api/attachments'
import { useAuthStore } from '@/stores/auth'
import { useProjectStore } from '@/stores/project'
import CommentSection from '@/components/CommentSection.vue'
import WorkItemLinksSection from '@/components/WorkItemLinksSection.vue'
import WorkItemCodeSection from '@/components/WorkItemCodeSection.vue'
import {
  UiAvatar,
  UiBadge,
  UiButton,
  UiCard,
  UiDateRange,
  UiInput,
  UiSelect,
  UiTextarea,
  cn,
  useToast,
  type SelectOption,
} from '@/ui'

const toast = useToast()

const route = useRoute()
const router = useRouter()
const auth = useAuthStore()
const project = useProjectStore()

const id = computed(() => Number(route.params.id))
const wi = ref<WorkItem | null>(null)
const loading = ref(true)
const saving = ref(false)
const errorMsg = ref('')
const dirty = ref(false)

const form = reactive({
  title: '',
  description: '',
  priority: 'p2' as WorkItemPriority,
  status: 'backlog' as WorkItemStatus,
  assignee_id: null as number | null,
  iteration_id: null as number | null,
  estimate_hours: null as number | null,
  start_date: '' as string,
  due_date: '' as string,
  severity: '' as string,
  reproduce_steps: '' as string,
})

const attachments = ref<Attachment[]>([])
const attachmentsLoading = ref(false)
const uploading = ref(false)

function markDirty() {
  dirty.value = true
}

async function bootstrap() {
  loading.value = true
  errorMsg.value = ''
  try {
    const data = await getWorkItem(id.value)
    wi.value = data
    await project.enter(data.project_id)
    form.title = data.title
    form.description = data.description ?? ''
    form.priority = data.priority
    form.status = data.status
    form.assignee_id = data.assignee_id
    form.iteration_id = data.iteration_id
    form.estimate_hours = data.estimate_hours ?? null
    form.start_date = data.start_date ?? ''
    form.due_date = data.due_date ?? ''
    form.severity = (data.extras as { severity?: string })?.severity ?? ''
    form.reproduce_steps =
      (data.extras as { reproduce_steps?: string })?.reproduce_steps ?? ''
    dirty.value = false
    await refreshAttachments()
  } catch (e) {
    console.error(e)
    errorMsg.value = '工作项不存在或你没有权限访问'
  } finally {
    loading.value = false
  }
}

async function refreshAttachments() {
  if (!wi.value) return
  attachmentsLoading.value = true
  try {
    attachments.value = await listAttachments('work_item', wi.value.id)
  } finally {
    attachmentsLoading.value = false
  }
}

onMounted(bootstrap)
watch(id, bootstrap)

async function save() {
  if (!wi.value) return
  if (form.title.trim().length === 0) {
    alert('标题不能为空')
    return
  }
  saving.value = true
  try {
    const extras: Record<string, unknown> = { ...(wi.value.extras as Record<string, unknown>) }
    if (wi.value.type === 'bug') {
      if (form.severity) extras.severity = form.severity
      else delete extras.severity
      if (form.reproduce_steps) extras.reproduce_steps = form.reproduce_steps
      else delete extras.reproduce_steps
    }
    const updated = await updateWorkItem(wi.value.id, {
      title: form.title,
      description: form.description,
      priority: form.priority,
      status: form.status,
      assignee_id: form.assignee_id,
      iteration_id: form.iteration_id,
      estimate_hours: form.estimate_hours,
      start_date: form.start_date || null,
      due_date: form.due_date || null,
      extras,
    })
    wi.value = updated
    dirty.value = false
  } finally {
    saving.value = false
  }
}

function onPickFile(e: Event) {
  const input = e.target as HTMLInputElement
  const file = input.files?.[0]
  if (file && wi.value) {
    uploadFile(file)
  }
  input.value = ''
}

async function uploadFile(file: File) {
  if (!wi.value) return
  uploading.value = true
  try {
    await uploadAttachment('work_item', wi.value.id, file)
    await refreshAttachments()
  } finally {
    uploading.value = false
  }
}

async function onDeleteAttachment(a: Attachment) {
  if (!confirm(`删除附件 ${a.filename}？`)) return
  await deleteAttachment(a.id)
  await refreshAttachments()
}

function canDeleteAttachment(a: Attachment) {
  if (a.uploader_id === auth.user?.id) return true
  if (auth.isSuperAdmin) return true
  return project.canManage
}

const projectName = computed(() => project.current?.name ?? '...')
const projectKey = computed(() => project.current?.key ?? '')

function goBack() {
  if (window.history.length > 1) router.back()
  else router.push('/')
}
async function copyLink() {
  if (!wi.value) return
  const url = `${window.location.origin}/work-items/${wi.value.id}`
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
  } catch (e) {
    console.error(e)
    toast.error('复制失败，请手动复制地址栏链接')
  }
}
function goProject() {
  if (wi.value) router.push({ name: 'project-list', params: { id: String(wi.value.project_id) } })
}

const reporterLabel = computed(() => {
  if (!wi.value) return ''
  return project.memberOf(wi.value.reporter_id)?.display_name ?? `#${wi.value.reporter_id}`
})

const STATUS_OPTIONS = computed<SelectOption[]>(() =>
  (['backlog', 'doing', 'reviewing', 'done'] as WorkItemStatus[]).map((s) => ({
    value: s,
    label: STATUS_META[s].label,
  })),
)
const PRIORITY_OPTIONS = computed<SelectOption[]>(() =>
  (['p0', 'p1', 'p2', 'p3'] as WorkItemPriority[]).map((p) => ({
    value: p,
    label: PRIORITY_META[p].label,
  })),
)
const ASSIGNEE_OPTIONS = computed<SelectOption[]>(() =>
  project.members.map((m) => ({
    value: m.user_id,
    label: `${m.display_name} @${m.username}`,
  })),
)
const ITERATION_OPTIONS = computed<SelectOption[]>(() =>
  project.iterations.map((it) => ({
    value: it.id,
    label: `${it.name}（${it.status}）`,
  })),
)
const SEVERITY_OPTIONS: SelectOption[] = [
  { value: 'blocker', label: 'blocker' },
  { value: 'critical', label: 'critical' },
  { value: 'major', label: 'major' },
  { value: 'minor', label: 'minor' },
  { value: 'trivial', label: 'trivial' },
]
</script>

<template>
  <div class="h-full flex flex-col bg-[var(--color-bg)] overflow-hidden rounded-lg border border-[var(--color-border)]">
    <!-- 错误态 -->
    <div v-if="errorMsg" class="flex-1 flex items-center justify-center">
      <UiCard padding="lg" class="text-center max-w-md">
        <div class="text-5xl mb-3">😕</div>
        <h2 class="text-lg font-semibold mb-2 text-[var(--color-text)]">{{ errorMsg }}</h2>
        <UiButton variant="primary" @click="router.push('/')">回到工作台</UiButton>
      </UiCard>
    </div>

    <template v-else-if="loading">
      <div class="flex-1 flex items-center justify-center text-[var(--color-text-muted)] gap-2">
        <Loader2 :size="18" class="animate-spin" />
        加载中…
      </div>
    </template>

    <template v-else-if="wi">
      <!-- 顶栏：返回 + 面包屑 -->
      <header class="flex-shrink-0 flex items-center gap-4 px-6 py-3 border-b border-[var(--color-border)] bg-[var(--color-surface)]">
        <UiButton variant="ghost" size="sm" @click="goBack">
          <ArrowLeft :size="14" />
          返回
        </UiButton>
        <nav class="flex items-center gap-1.5 text-sm text-[var(--color-text-muted)]">
          <button class="cursor-pointer hover:text-[var(--color-primary)] transition-colors" @click="router.push('/projects')">项目</button>
          <ChevronRight :size="14" class="text-[var(--color-text-faint)]" />
          <button class="cursor-pointer hover:text-[var(--color-primary)] transition-colors" @click="goProject">
            {{ projectKey }} · {{ projectName }}
          </button>
          <ChevronRight :size="14" class="text-[var(--color-text-faint)]" />
          <span class="font-mono font-semibold text-[var(--color-text)]">{{ wi.key }}</span>
        </nav>
        <span class="flex-1"></span>
        <button
          type="button"
          class="inline-flex items-center gap-1 cursor-pointer text-xs text-[var(--color-text-faint)] hover:text-[var(--color-primary)] transition-colors"
          @click="copyLink"
        >
          <Link2 :size="12" />
          复制链接
        </button>
      </header>

      <!-- Header: KEY + 标题 + chips + meta -->
      <section class="flex-shrink-0 px-6 pt-6 pb-4 bg-[var(--color-surface)] border-b border-[var(--color-border)]">
        <div class="flex items-center gap-2.5 mb-3">
          <span
            class="inline-flex items-center font-mono font-bold text-white text-sm tracking-wider px-2.5 py-1 rounded-md"
            :style="{ background: TYPE_META[wi.type].color }"
          >{{ wi.key }}</span>
          <UiBadge :color="TYPE_META[wi.type].color">{{ TYPE_META[wi.type].label }}</UiBadge>
          <UiBadge
            :color="STATUS_META[form.status].color"
          >{{ STATUS_META[form.status].label }}</UiBadge>
          <UiBadge :color="PRIORITY_META[form.priority].color" variant="outline" class="!border-current">
            {{ PRIORITY_META[form.priority].label }}
          </UiBadge>
        </div>
        <input
          v-model="form.title"
          class="block w-full bg-transparent text-[var(--color-text)] text-3xl font-bold tracking-tight px-0 py-1 border-0 outline-none focus:bg-[var(--color-surface-soft)] focus:px-3 focus:rounded-md transition-all"
          placeholder="工作项标题…"
          @input="markDirty"
        />
        <div class="flex items-center gap-3 mt-3 text-xs text-[var(--color-text-muted)]">
          <span class="inline-flex items-center gap-1">
            <UiAvatar :name="reporterLabel" :size="18" />
            <b class="text-[var(--color-text-soft)]">{{ reporterLabel }}</b>
            报告 ·
          </span>
          <span class="inline-flex items-center gap-1">
            <Clock :size="12" />
            {{ new Date(wi.created_at).toLocaleString() }}
          </span>
        </div>
      </section>

      <!-- 主体：左主区 + 右侧栏 -->
      <main class="flex-1 min-h-0 grid grid-cols-[1fr_320px] overflow-hidden">
        <div class="px-6 py-6 space-y-6 overflow-y-auto min-w-0">
          <!-- 描述 -->
          <section>
            <h3 class="text-xs font-bold tracking-wider text-[var(--color-text-faint)] uppercase mb-2">
              📝 描述（Markdown）
            </h3>
            <UiTextarea
              v-model="form.description"
              :rows="6"
              autosize
              placeholder="此处可写 Markdown，将在评论 / 通知里渲染"
              @update:model-value="markDirty"
            />
          </section>

          <!-- Bug 详情 -->
          <section v-if="wi.type === 'bug'">
            <h3 class="text-xs font-bold tracking-wider text-[var(--color-text-faint)] uppercase mb-2">
              🐛 Bug 详情
            </h3>
            <div class="grid grid-cols-[140px_1fr] gap-3 items-start">
              <div class="text-sm text-[var(--color-text-muted)] pt-1.5">严重度</div>
              <UiSelect
                v-model="form.severity"
                :options="SEVERITY_OPTIONS"
                placeholder="选择严重度"
                clearable
                @update:model-value="markDirty"
              />
              <div class="text-sm text-[var(--color-text-muted)] pt-1.5">复现步骤</div>
              <UiTextarea
                v-model="form.reproduce_steps"
                :rows="3"
                placeholder="1. ... 2. ... 期望: ... 实际: ..."
                @update:model-value="markDirty"
              />
            </div>
          </section>

          <!-- 关联（沿用现有，视觉自带分隔） -->
          <section class="rekaui-island">
            <WorkItemLinksSection :work-item-id="wi.id" />
          </section>

          <!-- 关联代码（工作项↔分支/PR 闭环） -->
          <section class="rekaui-island">
            <WorkItemCodeSection
              :work-item-id="wi.id"
              :project-id="wi.project_id"
              :item-key="wi.key"
              :title="wi.title"
            />
          </section>

          <!-- 讨论 -->
          <section class="rekaui-island">
            <CommentSection target-type="work_item" :target-id="wi.id" />
          </section>
        </div>

        <!-- 右侧栏 -->
        <aside class="border-l border-[var(--color-border)] bg-[var(--color-surface-soft)] px-5 py-6 space-y-5 overflow-y-auto">
          <div class="space-y-1.5">
            <div class="text-[10px] font-bold tracking-widest text-[var(--color-text-faint)] uppercase">状态</div>
            <UiSelect
              v-model="form.status"
              :options="STATUS_OPTIONS"
              size="md"
              @update:model-value="markDirty"
            />
          </div>
          <div class="space-y-1.5">
            <div class="text-[10px] font-bold tracking-widest text-[var(--color-text-faint)] uppercase">优先级</div>
            <UiSelect
              v-model="form.priority"
              :options="PRIORITY_OPTIONS"
              @update:model-value="markDirty"
            />
          </div>
          <div class="space-y-1.5">
            <div class="text-[10px] font-bold tracking-widest text-[var(--color-text-faint)] uppercase">经办人</div>
            <UiSelect
              v-model="form.assignee_id"
              :options="ASSIGNEE_OPTIONS"
              placeholder="未分配"
              clearable
              @update:model-value="markDirty"
            />
          </div>
          <div class="space-y-1.5">
            <div class="text-[10px] font-bold tracking-widest text-[var(--color-text-faint)] uppercase">报告人</div>
            <div class="flex items-center gap-2 text-sm text-[var(--color-text)] py-1">
              <UiAvatar :name="reporterLabel" :size="22" />
              {{ reporterLabel }}
            </div>
          </div>
          <div class="space-y-1.5">
            <div class="text-[10px] font-bold tracking-widest text-[var(--color-text-faint)] uppercase">归属迭代</div>
            <UiSelect
              v-model="form.iteration_id"
              :options="ITERATION_OPTIONS"
              placeholder="未排迭代"
              clearable
              @update:model-value="markDirty"
            />
          </div>

          <div class="space-y-1.5">
            <div class="text-[10px] font-bold tracking-widest text-[var(--color-text-faint)] uppercase flex items-center gap-1">
              <CalendarDays :size="12" /> 起止日期
            </div>
            <UiDateRange
              v-model:start="form.start_date"
              v-model:end="form.due_date"
              @update:start="markDirty"
              @update:end="markDirty"
            />
          </div>

          <div class="space-y-1.5">
            <div class="text-[10px] font-bold tracking-widest text-[var(--color-text-faint)] uppercase">预估工时（h）</div>
            <UiInput
              v-model="form.estimate_hours as unknown as string"
              type="number"
              size="md"
              @update:model-value="(v: string) => { form.estimate_hours = v === '' ? null : Number(v); markDirty() }"
            />
          </div>

          <!-- 附件 -->
          <div class="space-y-2">
            <div class="text-[10px] font-bold tracking-widest text-[var(--color-text-faint)] uppercase flex items-center gap-1">
              <Paperclip :size="12" /> 附件（{{ attachments.length }}）
            </div>
            <div v-if="attachmentsLoading" class="text-xs text-[var(--color-text-faint)]">加载中…</div>
            <div v-else-if="attachments.length === 0" class="text-xs text-[var(--color-text-faint)] py-1">还没有附件</div>
            <div v-else class="space-y-1.5">
              <div
                v-for="a in attachments"
                :key="a.id"
                class="flex items-center gap-2 text-xs py-1 border-b border-[var(--color-border)] last:border-b-0"
              >
                <span class="flex-1 truncate text-[var(--color-text)]" :title="a.filename">{{ a.filename }}</span>
                <span class="text-[var(--color-text-faint)] text-[11px]">{{ humanSize(a.size_bytes) }}</span>
                <button
                  class="text-[var(--color-text-muted)] hover:text-[var(--color-primary)] transition-colors"
                  title="下载"
                  @click="downloadAttachment(a.id, a.filename)"
                >
                  <Download :size="13" />
                </button>
                <button
                  v-if="canDeleteAttachment(a)"
                  class="text-[var(--color-text-muted)] hover:text-[var(--color-danger)] transition-colors"
                  title="删除"
                  @click="onDeleteAttachment(a)"
                >
                  <Trash2 :size="13" />
                </button>
              </div>
            </div>

            <label
              :class="cn(
                'flex items-center justify-center gap-1.5 w-full rounded-md cursor-pointer text-xs py-2 px-3',
                'bg-[var(--color-surface)] border border-dashed border-[var(--color-border-strong)] text-[var(--color-text-soft)]',
                'hover:border-[var(--color-primary)] hover:text-[var(--color-primary)]',
                uploading && 'opacity-60 cursor-not-allowed',
              )"
            >
              <UploadCloud :size="13" />
              <span>{{ uploading ? '上传中…' : '添加附件' }}</span>
              <input
                type="file"
                class="hidden"
                :disabled="uploading"
                @change="onPickFile"
              />
            </label>
          </div>
        </aside>
      </main>

      <!-- 底部操作条 -->
      <footer class="flex-shrink-0 flex items-center gap-3 px-6 py-3 bg-[var(--color-surface)] border-t border-[var(--color-border)]">
        <span v-if="dirty" class="inline-flex items-center gap-1 text-sm font-semibold text-[var(--color-warning)]">
          <span class="inline-block w-1.5 h-1.5 rounded-full bg-[var(--color-warning)] animate-pulse"></span>
          有未保存更改
        </span>
        <span v-else class="inline-flex items-center gap-1 text-sm text-[var(--color-text-faint)]">
          <Check :size="14" />
          所有修改已保存
        </span>
        <span class="flex-1"></span>
        <UiButton variant="secondary" @click="goBack">
          <X :size="14" />
          关闭
        </UiButton>
        <UiButton variant="primary" :loading="saving" :disabled="!dirty" @click="save">
          <Save :size="14" />
          保存
        </UiButton>
      </footer>
    </template>
  </div>
</template>
