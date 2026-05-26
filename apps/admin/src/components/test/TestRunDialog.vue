<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue'
import {
  toast,
  UiButton,
  UiDialog,
  UiInput,
  UiSelect,
  UiTextarea,
  type SelectOption,
} from '@/ui'
import { createTestRun, type RunResult, type TestRun } from '@/api/testRuns'

const props = defineProps<{
  modelValue: boolean
  testCaseId: number | null
  iterationId?: number | null
}>()
const emit = defineEmits<{
  (e: 'update:modelValue', v: boolean): void
  (e: 'created', run: TestRun): void
}>()

const openProxy = computed({
  get: () => props.modelValue,
  set: (v: boolean) => emit('update:modelValue', v),
})

const RESULT_OPTIONS: SelectOption[] = [
  { value: 'pass', label: '✓ 通过' },
  { value: 'fail', label: '✗ 失败' },
  { value: 'blocked', label: '⊘ 阻塞' },
  { value: 'skip', label: '⤳ 跳过' },
]

const form = reactive({
  result: 'pass' as RunResult,
  note: '',
  durationMs: '' as string, // 字符串存方便输入空值
})

const submitting = ref(false)

function reset() {
  form.result = 'pass'
  form.note = ''
  form.durationMs = ''
}

watch(
  () => props.modelValue,
  (open, wasOpen) => {
    if (open && !wasOpen) reset()
  },
)

async function onSubmit() {
  if (!props.testCaseId) {
    toast.error('缺少测试用例 ID')
    return
  }
  submitting.value = true
  try {
    const payload: {
      result: RunResult
      note?: string
      iteration_id?: number
      duration_ms?: number
    } = {
      result: form.result,
    }
    if (form.note.trim()) payload.note = form.note.trim()
    if (props.iterationId != null) payload.iteration_id = props.iterationId
    const dur = Number(form.durationMs)
    if (form.durationMs.trim() && Number.isFinite(dur) && dur >= 0) {
      payload.duration_ms = Math.round(dur)
    }
    const run = await createTestRun(props.testCaseId, payload)
    toast.success('已提交执行记录')
    emit('created', run)
    emit('update:modelValue', false)
  } finally {
    submitting.value = false
  }
}
</script>

<template>
  <UiDialog v-model:open="openProxy" :width="480" title="提交执行结果">
    <div class="flex flex-col gap-4">
      <div>
        <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
          执行结果 <span class="text-[var(--color-danger)]">*</span>
        </label>
        <UiSelect v-model="form.result" :options="RESULT_OPTIONS" />
      </div>

      <div>
        <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
          耗时（毫秒，可选）
        </label>
        <UiInput v-model="form.durationMs" placeholder="例如：3500" />
      </div>

      <div>
        <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
          备注
        </label>
        <UiTextarea
          v-model="form.note"
          :rows="3"
          placeholder="可选：截图链接、异常信息、补充说明…"
        />
      </div>
    </div>

    <template #footer>
      <UiButton variant="secondary" @click="openProxy = false">取消</UiButton>
      <UiButton variant="primary" :loading="submitting" @click="onSubmit">提交执行</UiButton>
    </template>
  </UiDialog>
</template>
