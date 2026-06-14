<script setup lang="ts">
import { ref, watch } from 'vue'
import { Shield, Trash2 } from 'lucide-vue-next'
import { UiDialog, UiButton, UiInput, toast, confirmDialog } from '@/ui'
import { errMsg } from '@/api/client'
import {
  listProtectionRules, putProtectionRule, deleteProtectionRule,
  type BranchProtectionRule,
} from '@/api/branchProtection'

const props = defineProps<{ open: boolean; repoId: number }>()
const emit = defineEmits<{ 'update:open': [boolean] }>()

const rules = ref<BranchProtectionRule[]>([])
const loading = ref(false)
const saving = ref(false)
const form = ref({
  branch: '',
  require_pr: true,
  no_force_push: true,
  no_delete: true,
  required_approvals: 1,
})

async function load() {
  loading.value = true
  try {
    rules.value = await listProtectionRules(props.repoId)
  } catch {
    rules.value = []
  } finally {
    loading.value = false
  }
}

watch(
  () => props.open,
  (o) => {
    if (o) load()
  },
)

async function onSave() {
  const branch = form.value.branch.trim()
  if (!branch) {
    toast.warning('请填写要保护的分支名')
    return
  }
  saving.value = true
  try {
    // 前端 clamp 0~10（与后端 put_rule 一致），避免越界等后端 400
    const approvals = Math.min(10, Math.max(0, Math.trunc(Number(form.value.required_approvals) || 0)))
    await putProtectionRule(props.repoId, {
      branch,
      require_pr: form.value.require_pr,
      no_force_push: form.value.no_force_push,
      no_delete: form.value.no_delete,
      required_approvals: approvals,
    })
    toast.success(`已保存「${branch}」保护规则`)
    form.value.branch = ''
    await load()
  } catch (e) {
    toast.error(errMsg(e, '保存失败'))
  } finally {
    saving.value = false
  }
}

async function onDelete(r: BranchProtectionRule) {
  const ok = await confirmDialog({
    title: '移除保护规则',
    message: `确定移除分支「${r.branch}」的保护？移除后可直推/强推/删除该分支。`,
    confirmText: '移除',
    type: 'danger',
  })
  if (!ok) return
  try {
    await deleteProtectionRule(props.repoId, r.id)
    toast.success('已移除')
    await load()
  } catch (e) {
    toast.error(errMsg(e, '移除失败'))
  }
}
</script>

<template>
  <UiDialog :open="open" title="分支保护" @update:open="emit('update:open', $event)">
    <div class="space-y-4">
      <!-- 现有规则 -->
      <div v-if="loading" class="text-sm text-[var(--color-text-faint)]">加载中…</div>
      <div v-else-if="rules.length === 0" class="text-sm text-[var(--color-text-faint)]">
        还没有保护规则。在下方为某个分支（如 main）添加保护。
      </div>
      <ul v-else class="space-y-2">
        <li
          v-for="r in rules"
          :key="r.id"
          class="flex items-start gap-2 p-3 rounded-lg border border-[var(--color-border)] bg-[var(--color-surface-soft)]"
        >
          <Shield :size="15" class="text-[var(--color-primary)] mt-0.5 shrink-0" />
          <div class="flex-1 min-w-0">
            <div class="font-mono text-sm text-[var(--color-text)]">{{ r.branch }}</div>
            <div class="text-xs text-[var(--color-text-faint)] mt-0.5 flex flex-wrap gap-x-3">
              <span v-if="r.require_pr">禁直推(走PR)</span>
              <span v-if="r.no_force_push">禁强推</span>
              <span v-if="r.no_delete">禁删除</span>
              <span v-if="r.required_approvals > 0">需 {{ r.required_approvals }} 个批准</span>
            </div>
          </div>
          <UiButton variant="ghost" size="sm" class="!text-[var(--color-danger)]" @click="onDelete(r)">
            <Trash2 :size="14" />
          </UiButton>
        </li>
      </ul>

      <!-- 新增/更新 -->
      <div class="space-y-2 pt-2 border-t border-dashed border-[var(--color-border)]">
        <label class="block text-xs text-[var(--color-text-faint)]">分支名（精确匹配，如 main）</label>
        <UiInput v-model="form.branch" placeholder="main" />
        <label class="flex items-center gap-2 text-sm text-[var(--color-text)]">
          <input v-model="form.require_pr" type="checkbox" /> 禁止直接推送（必须通过 PR 合并）
        </label>
        <label class="flex items-center gap-2 text-sm text-[var(--color-text)]">
          <input v-model="form.no_force_push" type="checkbox" /> 禁止强制（非快进）推送
        </label>
        <label class="flex items-center gap-2 text-sm text-[var(--color-text)]">
          <input v-model="form.no_delete" type="checkbox" /> 禁止删除分支
        </label>
        <div class="flex items-center gap-2">
          <label for="bp-approvals" class="text-sm text-[var(--color-text)]">合并需批准数</label>
          <UiInput id="bp-approvals" v-model="form.required_approvals" type="number" min="0" max="10" class="w-20" />
          <span class="text-xs text-[var(--color-text-faint)]">0 = 不要求（上限 10）</span>
        </div>
      </div>
    </div>
    <template #footer>
      <UiButton variant="ghost" @click="emit('update:open', false)">关闭</UiButton>
      <UiButton variant="primary" :loading="saving" @click="onSave">保存规则</UiButton>
    </template>
  </UiDialog>
</template>
