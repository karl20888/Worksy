<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { RouterLink } from 'vue-router'
import { Loader2, X } from 'lucide-vue-next'
import { toast, UiButton, UiDrawer, UiInput, UiSelect, UiTextarea, type SelectOption } from '@/ui'
import StepEditor from './StepEditor.vue'
import {
  createTestCase,
  getTestCase,
  updateTestCase,
  type Priority,
  type TestCase,
  type TestStep,
} from '@/api/testCases'
import { listWorkItems, type WorkItem } from '@/api/workItems'

const props = defineProps<{
  modelValue: boolean
  projectId: number
  editingId?: number | null
}>()
const emit = defineEmits<{
  (e: 'update:modelValue', v: boolean): void
  (e: 'saved', tc: TestCase): void
}>()

const openProxy = computed({
  get: () => props.modelValue,
  set: (v: boolean) => emit('update:modelValue', v),
})

const PRIORITY_OPTIONS: SelectOption[] = [
  { value: 'p0', label: 'P0 紧急' },
  { value: 'p1', label: 'P1 高' },
  { value: 'p2', label: 'P2 中' },
  { value: 'p3', label: 'P3 低' },
]

const isEdit = computed(() => props.editingId != null)
const drawerTitle = computed(() => (isEdit.value ? '编辑用例' : '新建用例'))

const form = reactive({
  story_id: 0 as number,
  title: '',
  priority: 'p2' as Priority,
  module: '',
  preconditions: '',
  steps: [] as TestStep[],
  postconditions: '',
})

const errors = reactive({ title: '', story_id: '' })
const loading = ref(false)
const saving = ref(false)
const currentTc = ref<TestCase | null>(null)
const stories = ref<WorkItem[]>([])
const storyEditUnlocked = ref(false)

const currentStory = computed(() => stories.value.find((s) => s.id === form.story_id) ?? null)

async function loadStories() {
  if (!props.projectId) {
    stories.value = []
    return
  }
  try {
    stories.value = await listWorkItems(props.projectId, { type: 'story' })
  } catch {
    stories.value = []
  }
}

onMounted(loadStories)
watch(() => props.projectId, loadStories)

function reset() {
  form.story_id = 0
  form.title = ''
  form.priority = 'p2'
  form.module = ''
  form.preconditions = ''
  form.postconditions = ''
  form.steps = [{ action: '', expected: '' }]
  errors.title = ''
  errors.story_id = ''
  currentTc.value = null
  storyEditUnlocked.value = false
}

async function loadEdit(id: number) {
  loading.value = true
  try {
    const t = await getTestCase(id)
    currentTc.value = t
    form.story_id = t.story_id
    form.title = t.title
    form.priority = t.priority
    form.module = t.module ?? ''
    form.preconditions = t.preconditions ?? ''
    form.steps = t.steps.length > 0 ? t.steps.map((s) => ({ ...s })) : [{ action: '', expected: '' }]
    form.postconditions = t.postconditions ?? ''
    errors.title = ''
    errors.story_id = ''
    storyEditUnlocked.value = false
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
  errors.story_id = ''
  let ok = true
  if (!form.title.trim()) {
    errors.title = '请输入用例标题'
    ok = false
  }
  if (!form.story_id) {
    errors.story_id = '请选择归属 Story'
    ok = false
  }
  return ok
}

async function onSave() {
  if (!validate()) return
  saving.value = true
  try {
    const payload = {
      title: form.title.trim(),
      priority: form.priority,
      module: form.module.trim() || undefined,
      preconditions: form.preconditions.trim() || undefined,
      steps: form.steps,
      postconditions: form.postconditions.trim() || undefined,
    }
    const tc = isEdit.value
      ? await updateTestCase(props.editingId!, {
          ...(storyEditUnlocked.value ? { story_id: form.story_id } : {}),
          title: payload.title,
          priority: payload.priority,
          module: payload.module ?? null,
          preconditions: payload.preconditions ?? null,
          steps: payload.steps,
          postconditions: payload.postconditions ?? null,
        })
      : await createTestCase(props.projectId, { story_id: form.story_id, ...payload })
    toast.success(isEdit.value ? '已保存' : `用例「${tc.title}」已创建`)
    emit('saved', tc)
    emit('update:modelValue', false)
  } finally {
    saving.value = false
  }
}

function closeDrawer() {
  emit('update:modelValue', false)
}
</script>

<template>
  <UiDrawer v-model:open="openProxy" :size="960" :title="drawerTitle">
    <!-- header -->
    <div
      class="sticky top-0 z-[5] flex items-center justify-between gap-3 px-5 py-3.5 bg-[var(--color-surface)] border-b border-[var(--color-border)]"
    >
      <div class="flex items-center gap-2.5 min-w-0">
        <span
          v-if="isEdit && currentTc"
          class="inline-block font-mono text-[13px] font-bold bg-[var(--color-primary)] text-white px-2.5 py-[3px] rounded-md tracking-wider"
        >
          {{ currentTc.key }}
        </span>
        <span class="text-[13px] text-[var(--color-text-muted)] font-medium">
          {{ drawerTitle }}
        </span>
      </div>
      <button
        type="button"
        class="w-8 h-8 inline-flex items-center justify-center rounded-md transition-colors cursor-pointer text-[var(--color-text-muted)] hover:bg-[var(--color-danger-soft)] hover:text-[var(--color-danger)]"
        title="关闭"
        @click="closeDrawer"
      >
        <X :size="14" />
      </button>
    </div>

    <!-- body -->
    <div class="flex-1 overflow-y-auto px-5 py-4">
      <div
        v-if="loading"
        class="inline-flex items-center gap-1.5 text-sm text-[var(--color-text-muted)] mb-3"
      >
        <Loader2 :size="14" class="animate-spin" />加载中…
      </div>

      <form class="flex flex-col gap-4" @submit.prevent="onSave">
        <div>
          <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
            归属 Story <span class="text-[var(--color-danger)]">*</span>
          </label>
          <div class="flex gap-2 items-center">
            <UiSelect
              v-if="!isEdit || storyEditUnlocked"
              v-model.number="form.story_id"
              :options="stories.map((s) => ({ value: s.id, label: `${s.key} ${s.title}` }))"
              placeholder="选择 Story"
              class="flex-1"
            />
            <div v-else class="flex-1 flex items-center gap-2 text-sm">
              <RouterLink
                v-if="currentStory"
                :to="{ name: 'work-item-page', params: { id: currentStory.id } }"
                class="font-mono text-xs px-2 py-0.5 rounded bg-[var(--color-primary-soft)] text-[var(--color-primary)] hover:underline"
              >
                {{ currentStory.key }}
              </RouterLink>
              <span v-if="currentStory">{{ currentStory.title }}</span>
              <span v-else class="text-[var(--color-text-faint)]">(未知 Story)</span>
            </div>
            <UiButton
              v-if="isEdit && !storyEditUnlocked"
              size="sm"
              variant="ghost"
              @click="storyEditUnlocked = true"
            >改归属</UiButton>
          </div>
          <p v-if="errors.story_id" class="text-xs text-[var(--color-danger)] mt-1">
            {{ errors.story_id }}
          </p>
        </div>

        <div>
          <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
            标题 <span class="text-[var(--color-danger)]">*</span>
          </label>
          <UiInput
            v-model="form.title"
            placeholder="测试用例标题（一句话说清测什么）"
            :error="!!errors.title"
          />
          <p v-if="errors.title" class="text-xs text-[var(--color-danger)] mt-1">
            {{ errors.title }}
          </p>
        </div>

        <div class="grid grid-cols-2 gap-3">
          <div>
            <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
              优先级
            </label>
            <UiSelect v-model="form.priority" :options="PRIORITY_OPTIONS" />
          </div>
          <div>
            <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
              模块
            </label>
            <UiInput v-model="form.module" placeholder="例如：登录 / 结算" />
          </div>
        </div>

        <div>
          <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
            前置条件
          </label>
          <UiTextarea v-model="form.preconditions" :rows="2" placeholder="例如：已注册账号" />
        </div>

        <div>
          <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
            测试步骤
          </label>
          <StepEditor v-model="form.steps" />
        </div>

        <div>
          <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
            后置条件
          </label>
          <UiTextarea v-model="form.postconditions" :rows="2" placeholder="例如：清理测试数据" />
        </div>
      </form>
    </div>

    <!-- footer -->
    <div
      class="flex justify-end items-center gap-2 px-5 py-3 border-t border-[var(--color-border)] bg-[var(--color-surface)]"
    >
      <UiButton variant="secondary" @click="closeDrawer">取消</UiButton>
      <UiButton variant="primary" :loading="saving" @click="onSave">
        {{ isEdit ? '保存' : '创建' }}
      </UiButton>
    </div>
  </UiDrawer>
</template>
