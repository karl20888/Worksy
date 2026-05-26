<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue'
import { Loader2, Maximize2, Minimize2, X } from 'lucide-vue-next'
import { toast, UiButton, UiDrawer, UiInput, UiSelect, type SelectOption } from '@/ui'
import RichEditor from '@/components/rich/RichEditor.vue'
import {
  createRequirement,
  getRequirement,
  REQUIREMENT_PRIORITY_META,
  REQUIREMENT_STATUS_META,
  updateRequirement,
  type Priority,
  type Requirement,
} from '@/api/requirements'

const props = defineProps<{
  modelValue: boolean
  projectId: number
  editingId?: number | null
}>()
const emit = defineEmits<{
  (e: 'update:modelValue', v: boolean): void
  (e: 'saved', req: Requirement): void
}>()

const loading = ref(false)
const submitting = ref(false)
const isEdit = computed(() => props.editingId != null)
const isFullscreen = ref(false)
const drawerSize = computed(() => (isFullscreen.value ? '100%' : 760))

const form = reactive({
  title: '',
  content: '',
  priority: 'p2' as Priority,
})

const errors = reactive({ title: '' })

/** 编辑模式下，缓存原始需求用于 header 展示 key / 状态等 */
const currentReq = ref<Requirement | null>(null)

const PRIORITY_OPTIONS: SelectOption[] = [
  { value: 'p0', label: 'P0 紧急' },
  { value: 'p1', label: 'P1 高' },
  { value: 'p2', label: 'P2 中' },
  { value: 'p3', label: 'P3 低' },
]

const drawerTitle = computed(() => (isEdit.value ? '编辑需求' : '新建需求'))

const openProxy = computed({
  get: () => props.modelValue,
  set: (v: boolean) => emit('update:modelValue', v),
})

function reset() {
  form.title = ''
  form.content = ''
  form.priority = 'p2'
  errors.title = ''
  currentReq.value = null
}

async function loadEdit(id: number) {
  loading.value = true
  try {
    const r = await getRequirement(id)
    currentReq.value = r
    form.title = r.title
    form.content = r.content ?? ''
    form.priority = r.priority
  } finally {
    loading.value = false
  }
}

watch(
  [() => props.modelValue, () => props.editingId],
  ([open, id], [oldOpen, oldId]) => {
    if (!open) return
    if (id != null) {
      if (id !== oldId || !oldOpen) loadEdit(id)
    } else if (!oldOpen) {
      reset()
    }
  },
)

function validate() {
  errors.title = ''
  if (!form.title.trim()) {
    errors.title = '请输入需求标题'
    return false
  }
  return true
}

async function onSubmit() {
  if (!validate()) return
  submitting.value = true
  try {
    let saved: Requirement
    if (isEdit.value) {
      saved = await updateRequirement(props.editingId!, {
        title: form.title.trim(),
        content: form.content,
        priority: form.priority,
      })
      toast.success('已保存')
    } else {
      saved = await createRequirement(props.projectId, {
        title: form.title.trim(),
        content: form.content,
        priority: form.priority,
      })
      toast.success(`需求「${saved.title}」已创建`)
    }
    emit('saved', saved)
    emit('update:modelValue', false)
  } finally {
    submitting.value = false
  }
}

function toggleFullscreen() {
  isFullscreen.value = !isFullscreen.value
}
function closeDrawer() {
  emit('update:modelValue', false)
}
</script>

<template>
  <UiDrawer v-model:open="openProxy" :size="drawerSize" :title="drawerTitle">
    <!-- header -->
    <div
      class="sticky top-0 z-[5] flex flex-col gap-2.5 px-5 py-3.5 bg-[var(--color-surface)] border-b border-[var(--color-border)]"
    >
      <div class="flex items-center justify-between gap-3">
        <div class="flex items-center gap-2.5 min-w-0">
          <span
            v-if="isEdit && currentReq"
            class="inline-block font-mono text-[13px] font-bold bg-[var(--color-primary)] text-white px-2.5 py-[3px] rounded-md tracking-wider"
          >
            {{ currentReq.key }}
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
            type="button"
            class="w-8 h-8 inline-flex items-center justify-center rounded-md transition-colors cursor-pointer text-[var(--color-text-muted)] hover:bg-[var(--color-danger-soft)] hover:text-[var(--color-danger)]"
            title="关闭"
            @click="closeDrawer"
          >
            <X :size="14" />
          </button>
        </div>
      </div>

      <h2
        v-if="isEdit && form.title"
        class="m-0 text-xl font-bold text-[var(--color-text)] leading-snug"
      >
        {{ form.title }}
      </h2>

      <div v-if="isEdit && currentReq" class="flex items-center gap-1.5 flex-wrap">
        <span
          class="inline-block px-2 py-0.5 rounded text-[11px] font-semibold"
          :class="REQUIREMENT_STATUS_META[currentReq.status].color"
        >
          {{ REQUIREMENT_STATUS_META[currentReq.status].label }}
        </span>
        <span
          class="inline-flex items-center px-1.5 py-0.5 rounded text-[10px] font-bold text-white"
          :style="{ background: REQUIREMENT_PRIORITY_META[currentReq.priority].color }"
        >
          {{ REQUIREMENT_PRIORITY_META[currentReq.priority].label }}
        </span>
      </div>
    </div>

    <!-- body -->
    <div class="flex-1 overflow-y-auto px-5 py-4">
      <div
        v-if="loading"
        class="inline-flex items-center gap-1.5 text-sm text-[var(--color-text-muted)] mb-3"
      >
        <Loader2 :size="14" class="animate-spin" />加载中…
      </div>

      <div :class="isFullscreen ? 'mx-auto max-w-[880px] w-full' : ''">
        <form class="flex flex-col gap-4" @submit.prevent="onSubmit">
          <div>
            <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
              标题 <span class="text-[var(--color-danger)]">*</span>
            </label>
            <UiInput
              v-model="form.title"
              placeholder="一句话说清这个需求要解决什么"
              :error="!!errors.title"
            />
            <p v-if="errors.title" class="text-xs text-[var(--color-danger)] mt-1">
              {{ errors.title }}
            </p>
          </div>

          <div>
            <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
              优先级
            </label>
            <div class="w-[200px]">
              <UiSelect v-model="form.priority" :options="PRIORITY_OPTIONS" />
            </div>
          </div>

          <div>
            <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
              详细描述
            </label>
            <RichEditor v-model="form.content" placeholder="背景、目标、验收标准、范围…" />
          </div>
        </form>
      </div>
    </div>

    <!-- footer -->
    <div
      class="flex justify-end items-center gap-2 px-5 py-3 border-t border-[var(--color-border)] bg-[var(--color-surface)]"
    >
      <UiButton variant="secondary" @click="closeDrawer">取消</UiButton>
      <UiButton variant="primary" :loading="submitting" @click="onSubmit">
        {{ isEdit ? '保存' : '创建' }}
      </UiButton>
    </div>
  </UiDrawer>
</template>
