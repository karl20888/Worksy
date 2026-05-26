<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { Loader2, ArrowRight } from 'lucide-vue-next'
import { toast, UiButton, UiDialog, UiTextarea } from '@/ui'
import {
  bugTransition,
  getBugExtras,
  BUG_STATUS_META,
  type BugAction,
  type BugExtras,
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
const loadingExtras = ref(false)
const extras = ref<BugExtras | null>(null)

const dialogTitle = computed(() =>
  props.action ? ACTION_LABELS[props.action] : 'Bug 状态流转',
)
const dialogDesc = computed(() =>
  props.action ? ACTION_DESCS[props.action] : '',
)
const isVerify = computed(() => props.action === 'verify')

/** verify 模式下，从 extras.related_runs 取测试用例 ID 列表（去重） */
const linkedTestCaseIds = computed(() => {
  if (!extras.value) return [] as number[]
  const ids = new Set<number>()
  for (const r of extras.value.related_runs ?? []) {
    if (r.test_case_id) ids.add(r.test_case_id)
  }
  return Array.from(ids)
})

const route = useRoute()
const router = useRouter()

async function loadExtras(id: number) {
  loadingExtras.value = true
  extras.value = null
  try {
    extras.value = await getBugExtras(id)
  } catch {
    // 拿不到附加信息也不阻塞简单流转
    extras.value = null
  } finally {
    loadingExtras.value = false
  }
}

watch(
  [() => props.modelValue, () => props.bugId, () => props.action],
  ([open, id, action], [oldOpen]) => {
    if (!open) return
    if (!oldOpen) {
      form.reason = ''
      extras.value = null
      // 只在 verify 时拉 extras（其它动作不需要）
      if (action === 'verify' && id != null) loadExtras(id)
    }
  },
)

async function submit(extra: { test_run_id?: number } = {}) {
  if (!props.bugId || !props.action) {
    toast.error('缺少 Bug ID 或动作')
    return
  }
  submitting.value = true
  try {
    const payload: { action: BugAction; reason?: string; test_run_id?: number } = {
      action: props.action,
    }
    if (form.reason.trim()) payload.reason = form.reason.trim()
    if (extra.test_run_id != null) payload.test_run_id = extra.test_run_id
    const res = await bugTransition(props.bugId, payload)
    toast.success(`已 ${ACTION_LABELS[props.action]} → ${BUG_STATUS_META[res.bug_status].label}`)
    emit('transitioned', res)
    emit('update:modelValue', false)
  } finally {
    submitting.value = false
  }
}

function goToTestCaseForVerify(tcId: number) {
  if (!props.bugId) return
  router.push({
    name: 'project-test-case-detail',
    params: { id: route.params.id, tcId },
    query: { return_bug: String(props.bugId) },
  })
  emit('update:modelValue', false)
}
</script>

<template>
  <UiDialog
    v-model:open="openProxy"
    :width="isVerify ? 560 : 480"
    :title="dialogTitle"
    :description="dialogDesc"
  >
    <div class="flex flex-col gap-4">
      <!-- verify 模式：展示已关联的测试用例 -->
      <template v-if="isVerify">
        <div
          v-if="loadingExtras"
          class="inline-flex items-center gap-1.5 text-sm text-[var(--color-text-muted)]"
        >
          <Loader2 :size="14" class="animate-spin" />正在加载关联用例…
        </div>

        <div
          v-else-if="linkedTestCaseIds.length > 0"
          class="rounded-md border border-[var(--color-border)] bg-[var(--color-surface-soft)] p-3"
        >
          <div class="flex items-center justify-between mb-2">
            <span class="text-xs font-semibold text-[var(--color-text-soft)]">
              关联的测试用例（{{ linkedTestCaseIds.length }}）
            </span>
            <span class="text-[11px] text-[var(--color-text-muted)]">
              建议先去执行用例确认
            </span>
          </div>
          <ul class="flex flex-col gap-1.5">
            <li
              v-for="tcId in linkedTestCaseIds"
              :key="tcId"
              class="flex items-center justify-between gap-2 px-2 py-1.5 rounded bg-[var(--color-surface)] border border-[var(--color-border)]"
            >
              <span class="font-mono text-xs text-[var(--color-text-soft)]">用例 #{{ tcId }}</span>
              <button
                type="button"
                class="inline-flex items-center gap-1 text-xs text-[var(--color-primary)] hover:underline"
                @click="goToTestCaseForVerify(tcId)"
              >
                跳到执行 <ArrowRight :size="12" />
              </button>
            </li>
          </ul>
        </div>

        <div
          v-else
          class="rounded-md border border-dashed border-[var(--color-border)] p-3 text-xs text-[var(--color-text-muted)]"
        >
          该 Bug 没有关联的测试用例，可直接验证。
        </div>
      </template>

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
        {{ isVerify ? '直接验证' : `确认${ACTION_LABELS[props.action ?? 'fix']}` }}
      </UiButton>
    </template>
  </UiDialog>
</template>
