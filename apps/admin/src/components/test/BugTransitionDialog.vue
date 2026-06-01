<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue'
import { toast, UiButton, UiDialog, UiTextarea } from '@/ui'
import {
  bugTransition,
  BUG_STATUS_META,
  type BugAction,
  type BugStatus,
} from '@/api/workItems'

const props = defineProps<{
  modelValue: boolean
  bugId: number | null
  action: BugAction | null
}>()
const emit = defineEmits<{
  (e: 'update:modelValue', v: boolean): void
  (e: 'transitioned', payload: { bug_status: BugStatus; key: string }): void
}>()

const openProxy = computed({
  get: () => props.modelValue,
  set: (v: boolean) => emit('update:modelValue', v),
})

const ACTION_LABELS: Record<BugAction, string> = {
  assign: '指派处理',
  fix: '标记修复',
  verify: '验证',
  close: '关闭',
  reopen: '重启',
}

const ACTION_DESCS: Record<BugAction, string> = {
  assign: '将 Bug 状态置为「处理中」',
  fix: '开发完成，等待 QA 验证',
  verify: '验证 Bug 已修复并关闭',
  close: '关闭该 Bug（不再处理）',
  reopen: '重新打开该 Bug',
}

const form = reactive({ reason: '' })
const submitting = ref(false)

const dialogTitle = computed(() =>
  props.action ? ACTION_LABELS[props.action] : 'Bug 状态流转',
)
const dialogDesc = computed(() =>
  props.action ? ACTION_DESCS[props.action] : '',
)

watch(
  [() => props.modelValue, () => props.bugId, () => props.action],
  ([open], [oldOpen]) => {
    if (!open) return
    if (!oldOpen) {
      form.reason = ''
    }
  },
)

async function submit() {
  if (!props.bugId || !props.action) {
    toast.error('缺少 Bug ID 或动作')
    return
  }
  submitting.value = true
  try {
    const payload: { action: BugAction; reason?: string } = {
      action: props.action,
    }
    if (form.reason.trim()) payload.reason = form.reason.trim()
    const res = await bugTransition(props.bugId, payload)
    toast.success(`已 ${ACTION_LABELS[props.action]} → ${BUG_STATUS_META[res.bug_status].label}`)
    emit('transitioned', res)
    emit('update:modelValue', false)
  } finally {
    submitting.value = false
  }
}
</script>

<template>
  <UiDialog
    v-model:open="openProxy"
    :width="480"
    :title="dialogTitle"
    :description="dialogDesc"
  >
    <div class="flex flex-col gap-4">
      <div>
        <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
          备注（可选）
        </label>
        <UiTextarea
          v-model="form.reason"
          :rows="3"
          placeholder="说明本次流转的原因 / 上下文（会出现在审计日志中）"
        />
      </div>
    </div>

    <template #footer>
      <UiButton variant="secondary" @click="openProxy = false">取消</UiButton>
      <UiButton variant="primary" :loading="submitting" @click="submit()">
        确认{{ ACTION_LABELS[props.action ?? 'fix'] }}
      </UiButton>
    </template>
  </UiDialog>
</template>
