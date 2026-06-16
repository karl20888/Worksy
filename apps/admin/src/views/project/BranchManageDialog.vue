<script setup lang="ts">
import { ref } from 'vue'
import { GitBranch, Trash2, Plus } from 'lucide-vue-next'
import { UiDialog, UiButton, UiInput, toast, confirmDialog } from '@/ui'
import { errMsg } from '@/api/client'
import { createBranch, deleteBranch, type BranchItem } from '@/api/repos'

const props = defineProps<{
  open: boolean
  repoId: number
  branches: BranchItem[]
  defaultBranch: string
  fromRef: string
}>()
const emit = defineEmits<{ 'update:open': [boolean]; changed: [] }>()

const newName = ref('')
const creating = ref(false)

async function onCreate() {
  const name = newName.value.trim()
  if (!name) {
    toast.warning('请填写分支名')
    return
  }
  creating.value = true
  try {
    await createBranch(props.repoId, name, props.fromRef || props.defaultBranch)
    toast.success(`已从 ${props.fromRef || props.defaultBranch} 创建分支 ${name}`)
    newName.value = ''
    emit('changed')
  } catch (e) {
    toast.error(errMsg(e, '创建分支失败'))
  } finally {
    creating.value = false
  }
}

async function onDelete(b: BranchItem) {
  const ok = await confirmDialog({
    title: '删除分支',
    message: `确定删除分支「${b.name}」？此操作不可恢复。`,
    confirmText: '删除',
    type: 'danger',
  })
  if (!ok) return
  try {
    await deleteBranch(props.repoId, b.name)
    toast.success(`已删除分支 ${b.name}`)
    emit('changed')
  } catch (e) {
    toast.error(errMsg(e, '删除分支失败'))
  }
}
</script>

<template>
  <UiDialog :open="open" title="分支管理" @update:open="emit('update:open', $event)">
    <div class="space-y-4">
      <!-- 新建 -->
      <div class="space-y-2">
        <label class="block text-xs text-[var(--color-text-faint)]">
          从 <span class="font-mono text-[var(--color-text)]">{{ fromRef || defaultBranch }}</span> 新建分支
        </label>
        <div class="flex gap-2">
          <UiInput v-model="newName" placeholder="如 feature/login" class="flex-1" />
          <UiButton variant="primary" :loading="creating" @click="onCreate"><Plus :size="14" /> 创建</UiButton>
        </div>
      </div>

      <!-- 列表 + 删除 -->
      <div class="space-y-1 pt-2 border-t border-dashed border-[var(--color-border)]">
        <div
          v-for="b in branches"
          :key="b.name"
          class="flex items-center gap-2 px-2 py-1.5 rounded hover:bg-[var(--color-surface-soft)]"
        >
          <GitBranch :size="13" class="text-[var(--color-text-muted)] shrink-0" />
          <span class="font-mono text-sm text-[var(--color-text)] flex-1 truncate">{{ b.name }}</span>
          <span v-if="b.name === defaultBranch" class="text-xs text-[var(--color-text-faint)]">默认</span>
          <UiButton
            v-else
            variant="ghost"
            size="sm"
            class="!text-[var(--color-danger)]"
            @click="onDelete(b)"
          >
            <Trash2 :size="13" />
          </UiButton>
        </div>
      </div>
    </div>
    <template #footer>
      <UiButton variant="ghost" @click="emit('update:open', false)">关闭</UiButton>
    </template>
  </UiDialog>
</template>
