<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue'
import { useRouter } from 'vue-router'
import { toast, confirmDialog } from '@/ui'
import { Loader2, Plus } from 'lucide-vue-next'
import type { AxiosError } from 'axios'
import {
  createProject,
  deleteProject,
  listProjects,
  type Project,
} from '@/api/projects'
import type { ApiErrorBody } from '@/api/client'
import { ROLE_LABELS } from '@/api/members'
import {
  fetchOverview,
  type OverviewProjectRow,
} from '@/api/dashboard'
import { STATUS_META } from '@/api/workItems'
import EmptyArt from '@/components/EmptyArt.vue'
import { UiButton, UiDialog, UiInput, UiTextarea } from '@/ui'
import { useFormValidation } from '@/composables/useFormValidation'

const router = useRouter()
const projects = ref<Project[]>([])
const stats = ref<Record<number, OverviewProjectRow>>({})
const loading = ref(false)
const dialogOpen = ref(false)
const submitting = ref(false)

const form = reactive({
  key: '',
  name: '',
  description: '',
})

const { errors, validateField, validateAll } = useFormValidation(form, {
  key(v) {
    const s = v as string
    if (!s) return '请输入项目 key'
    if (!/^[a-zA-Z][a-zA-Z0-9-]{1,19}$/.test(s)) return '字母开头，2-20 位字母/数字/减号'
    return ''
  },
  name(v) {
    const s = v as string
    if (!s) return '请输入项目名称'
    if (s.length > 100) return '不超过 100 字'
    return ''
  },
})

async function refresh() {
  loading.value = true
  try {
    const [projList, overview] = await Promise.all([
      listProjects(),
      fetchOverview().catch(() => ({ projects: [], totals: { projects: 0, total_work_items: 0, done: 0, open_bugs: 0, progress: 0 } })),
    ])
    projects.value = projList
    const map: Record<number, OverviewProjectRow> = {}
    for (const p of overview.projects) map[p.id] = p
    stats.value = map
  } finally {
    loading.value = false
  }
}

onMounted(refresh)

function openDialog() {
  form.key = ''
  form.name = ''
  form.description = ''
  errors.key = ''
  errors.name = ''
  dialogOpen.value = true
}

async function onSubmit() {
  if (!validateAll()) return
  submitting.value = true
  try {
    const proj = await createProject({
      key: form.key,
      name: form.name,
      description: form.description || undefined,
    })
    toast.success(`项目 ${proj.key} 已创建`)
    dialogOpen.value = false
    await refresh()
  } catch (e) {
    const ax = e as AxiosError<ApiErrorBody>
    if (ax?.response?.status === 409) {
      errors.key = ax.response.data?.message ?? '项目 key 已存在'
    }
  } finally {
    submitting.value = false
  }
}

function goProject(p: Project) {
  router.push({ name: 'project-overview', params: { id: p.id } })
}

async function onArchive(p: Project, ev: Event) {
  ev.stopPropagation()
  if (!(await confirmDialog({ message: `确定归档项目「${p.name}」？`, type: 'warning' }))) return
  await deleteProject(p.id)
  toast.success('已归档')
  await refresh()
}

function projectAccent(key: string): string {
  const palette = [
    '#4a6db5', '#4e7e6b', '#9a6b3b', '#7b5b9a',
    '#3f7180', '#a55a5a', '#5d6280',
  ]
  let hash = 0
  for (const c of key) hash = (hash * 31 + c.charCodeAt(0)) % 1000003
  return palette[hash % palette.length]
}

const ringCircumference = 2 * Math.PI * 32
function ringDash(percent: number) {
  return `${(percent / 100) * ringCircumference} ${ringCircumference}`
}

const activeProjects = computed(() => projects.value.filter((p) => p.status === 'active'))
const archivedProjects = computed(() => projects.value.filter((p) => p.status === 'archived'))
</script>

<template>
  <div class="flex flex-col gap-5">
    <!-- ============ 头部 ============ -->
    <div class="flex justify-between items-center">
      <div>
        <h2 class="m-0 text-[22px] font-bold text-[var(--color-text)]">项目</h2>
        <div class="text-[13px] text-[var(--color-text-muted)] mt-1">
          {{ activeProjects.length }} 个进行中 · {{ archivedProjects.length }} 个已归档
        </div>
      </div>
      <UiButton variant="primary" @click="openDialog">
        <Plus :size="14" />
        新建项目
      </UiButton>
    </div>

    <EmptyArt
      v-if="!loading && projects.length === 0"
      type="box"
      title="还没有项目"
      hint="从右上角「新建项目」开始你的协作之旅吧"
    />

    <!-- 加载小提示 -->
    <div
      v-if="loading"
      class="inline-flex items-center gap-1.5 text-sm text-[var(--color-text-muted)]"
    >
      <Loader2 :size="14" class="animate-spin" />
      加载中…
    </div>

    <!-- ============ 项目卡片网格 ============ -->
    <div class="grid grid-cols-[repeat(auto-fill,minmax(300px,1fr))] gap-[18px]">
      <div
        v-for="p in projects"
        :key="p.id"
        class="group rounded-xl border border-[var(--color-border)] bg-[var(--color-surface)] overflow-hidden cursor-pointer shadow-[var(--shadow-sm)] transition-all hover:-translate-y-0.5 hover:shadow-[var(--shadow-lg)] hover:border-[var(--color-primary)]"
        @click="goProject(p)"
      >
        <!-- 卡片头部（accent 色） -->
        <div
          class="relative px-[18px] py-4 text-white"
          :style="{ background: projectAccent(p.key) }"
        >
          <div class="flex items-center gap-1.5 mb-2.5 flex-wrap">
            <span class="inline-block px-2 py-[3px] rounded-md font-bold text-xs bg-white/[0.22] border border-white/30">
              {{ p.key }}
            </span>
            <span
              v-if="p.my_role"
              class="inline-block px-2 py-[3px] rounded-md font-semibold text-[11px] bg-white/[0.18] border border-white/20"
            >
              {{ ROLE_LABELS[p.my_role] }}
            </span>
            <span
              v-if="p.status === 'archived'"
              class="inline-block px-2 py-[3px] rounded-md font-semibold text-[11px] bg-white/[0.18] border border-white/20"
            >
              已归档
            </span>
          </div>
          <div class="text-[17px] font-bold tracking-wide">{{ p.name }}</div>
          <!-- 底部斜切装饰（透出表面色） -->
          <div
            class="absolute -bottom-px left-0 right-0 h-3.5 bg-[var(--color-surface)]"
            style="clip-path: polygon(0 100%, 100% 100%, 100% 0, 0 60%);"
          />
        </div>

        <!-- 卡片主体：完成度环 + 状态分布 -->
        <div class="flex items-center gap-[18px] p-[18px]">
          <div class="relative w-[88px] h-[88px] shrink-0">
            <svg class="w-[88px] h-[88px] -rotate-90" viewBox="0 0 80 80">
              <circle
                cx="40" cy="40" r="32"
                fill="none"
                stroke="var(--color-border)"
                stroke-width="8"
              />
              <circle
                cx="40" cy="40" r="32"
                fill="none"
                stroke="var(--color-primary)"
                stroke-width="8"
                stroke-linecap="round"
                class="transition-[stroke-dasharray] duration-500 ease-out"
                :stroke-dasharray="ringDash(stats[p.id]?.progress ?? 0)"
              />
            </svg>
            <div class="absolute inset-0 flex flex-col items-center justify-center">
              <div class="text-lg font-extrabold leading-none text-[var(--color-primary)]">
                {{ (stats[p.id]?.progress ?? 0).toFixed(0) }}<small class="text-[10px] font-semibold">%</small>
              </div>
              <div class="text-[10px] mt-0.5 text-[var(--color-text-faint)]">完成度</div>
            </div>
          </div>

          <div class="flex-1 grid grid-cols-2 gap-y-1 gap-x-3.5">
            <div
              v-for="s in (['backlog','doing','reviewing','done'] as const)"
              :key="s"
              class="flex items-center justify-between text-xs"
            >
              <span class="font-medium" :style="{ color: STATUS_META[s].color }">
                {{ STATUS_META[s].label }}
              </span>
              <span class="font-bold text-[var(--color-text)]">{{ stats[p.id]?.[s] ?? 0 }}</span>
            </div>
          </div>
        </div>

        <!-- 卡片底部 -->
        <div
          class="flex justify-between items-center px-[18px] py-2.5 border-t border-[var(--color-border)] bg-[var(--color-surface-soft)] text-xs"
        >
          <div class="text-[var(--color-text-faint)]">
            <span v-if="stats[p.id]?.current_iteration">
              📍 {{ stats[p.id].current_iteration!.name }}
            </span>
            <span v-else>暂无迭代</span>
          </div>
          <div class="flex items-center gap-2.5">
            <span
              v-if="stats[p.id]?.bug_open"
              class="px-2 py-0.5 rounded-full font-semibold bg-[var(--color-danger-soft)] text-[var(--color-danger)]"
            >
              🐛 {{ stats[p.id].bug_open }}
            </span>
            <span class="text-[var(--color-text-faint)]">{{ stats[p.id]?.member_count ?? '?' }} 人</span>
            <button
              v-if="p.my_role === 'owner' && p.status !== 'archived'"
              type="button"
              class="text-[var(--color-danger)] hover:underline cursor-pointer"
              @click="onArchive(p, $event)"
            >
              归档
            </button>
          </div>
        </div>
      </div>
    </div>

    <!-- ============ 新建项目对话框 ============ -->
    <UiDialog v-model:open="dialogOpen" title="新建项目" :width="480">
      <form class="flex flex-col gap-4" @submit.prevent="onSubmit">
        <div>
          <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
            项目 Key
            <span class="text-[var(--color-danger)]">*</span>
          </label>
          <UiInput
            v-model="form.key"
            placeholder="字母开头，2-20 位，如 my-project、Web"
            maxlength="20"
            :error="!!errors.key"
            @update:model-value="(v: string) => (form.key = v.replace(/[^a-zA-Z0-9-]/g, ''))"
            @blur="validateField('key')"
            @input="errors.key = ''"
          />
          <p v-if="errors.key" class="text-xs text-[var(--color-danger)] mt-1">{{ errors.key }}</p>
          <p v-else class="text-xs text-[var(--color-text-faint)] mt-1">
            工作项编号会自动拼接，如 WEB-1、WEB-2…
          </p>
        </div>

        <div>
          <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
            项目名称
            <span class="text-[var(--color-danger)]">*</span>
          </label>
          <UiInput
            v-model="form.name"
            placeholder="给项目起个名字"
            :error="!!errors.name"
            @blur="validateField('name')"
            @input="errors.name = ''"
          />
          <p v-if="errors.name" class="text-xs text-[var(--color-danger)] mt-1">{{ errors.name }}</p>
        </div>

        <div>
          <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
            描述（可选）
          </label>
          <UiTextarea
            v-model="form.description"
            :rows="3"
            maxlength="2000"
            placeholder="一句话介绍这个项目"
          />
        </div>
      </form>

      <template #footer>
        <UiButton variant="secondary" @click="dialogOpen = false">取消</UiButton>
        <UiButton variant="primary" :loading="submitting" @click="onSubmit">创建</UiButton>
      </template>
    </UiDialog>
  </div>
</template>
