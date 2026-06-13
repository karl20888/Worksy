<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { Loader2, Pencil, Trash2 } from 'lucide-vue-next'
import { UiTabs, UiButton, UiDialog, UiInput, toast, confirmDialog } from '@/ui'
import { errMsg } from '@/api/client'
import {
  listBranches, getRepo, updateRepo, deleteRepo,
  type BranchItem, type RepoListItem,
} from '@/api/repos'
import { useProjectStore } from '@/stores/project'
import { useAuthStore } from '@/stores/auth'
import BranchSwitcher from './BranchSwitcher.vue'
import RepoFileBrowser from './RepoFileBrowser.vue'
import CommitList from './CommitList.vue'

const route = useRoute()
const router = useRouter()
const repoId = computed(() => Number(route.params.repoId))

const projectStore = useProjectStore()
const authStore = useAuthStore()
const canWrite = computed(() => {
  if (authStore.isSuperAdmin) return true
  return ['owner', 'pm', 'dev'].includes(projectStore.myRole ?? '')
})

const repo = ref<RepoListItem | null>(null)
const branches = ref<BranchItem[]>([])
const currentRef = ref('')
const loading = ref(false)
const subTab = ref('files')

const SUB_TABS = [
  { value: 'files', label: '代码' },
  { value: 'commits', label: '提交' },
]

async function init() {
  loading.value = true
  try {
    repo.value = await getRepo(repoId.value)
    const b = await listBranches(repoId.value)
    branches.value = b.branches
    currentRef.value = b.default_branch
  } finally {
    loading.value = false
  }
}
onMounted(init)

// ── 编辑仓库 ──────────────────────────────────────────
const editOpen = ref(false)
const submitting = ref(false)
const form = ref({ name: '', description: '', default_branch: '' })

function openEdit() {
  if (!repo.value) return
  form.value = {
    name: repo.value.name,
    description: repo.value.description ?? '',
    default_branch: repo.value.default_branch,
  }
  editOpen.value = true
}

async function onSaveEdit() {
  if (!repo.value) return
  if (!form.value.name.trim()) {
    toast.warning('请填写仓库名称')
    return
  }
  submitting.value = true
  try {
    repo.value = await updateRepo(repoId.value, {
      name: form.value.name.trim(),
      description: form.value.description.trim(),
      default_branch: form.value.default_branch.trim() || undefined,
    })
    editOpen.value = false
    toast.success('已保存')
  } catch (e) {
    toast.error(errMsg(e, '保存失败'))
  } finally {
    submitting.value = false
  }
}

async function onDelete() {
  if (!repo.value) return
  const ok = await confirmDialog({
    title: '删除仓库',
    message: `确定删除「${repo.value.name}」？仓库将从列表移除、界面不再可见（如需找回请联系管理员）。`,
    confirmText: '删除',
    type: 'danger',
  })
  if (!ok) return
  try {
    await deleteRepo(repoId.value)
    toast.success('仓库已删除')
    router.push({ name: 'project-code', params: { id: route.params.id } })
  } catch (e) {
    toast.error(errMsg(e, '删除失败'))
  }
}
</script>
<template>
  <div class="p-6 space-y-4">
    <div v-if="loading && !repo" class="p-12 text-center text-[var(--color-text-faint)]">
      <Loader2 class="inline-block animate-spin mr-1" :size="16" /> 加载中…
    </div>
    <template v-else>
      <div class="flex items-center gap-3 flex-wrap">
        <h2 class="text-lg font-semibold text-[var(--color-text)]">{{ repo?.name }}</h2>
        <span class="font-mono text-xs text-[var(--color-text-muted)]">{{ repo?.slug }}</span>
        <div class="flex-1" />
        <BranchSwitcher
          v-if="branches.length"
          v-model="currentRef"
          :branches="branches"
        />
        <UiButton v-if="canWrite" variant="ghost" size="sm" @click="openEdit">
          <Pencil :size="14" /> 编辑
        </UiButton>
        <UiButton v-if="canWrite" variant="ghost" size="sm" class="!text-[var(--color-danger)]" @click="onDelete">
          <Trash2 :size="14" /> 删除
        </UiButton>
      </div>

      <div class="flex items-end gap-0 border-b border-[var(--color-border)]">
        <UiTabs v-model="subTab" :items="SUB_TABS" class="border-b-0" />
        <RouterLink
          :to="{ name: 'project-repo-pulls', params: { id: route.params.id, repoId } }"
          class="relative px-4 py-2 text-sm font-medium cursor-pointer outline-none transition-colors -mb-px"
          :class="$route.name?.toString().startsWith('project-repo-pulls') || $route.name === 'project-pr-detail'
            ? 'text-[var(--color-primary)]'
            : 'text-[var(--color-text-muted)] hover:text-[var(--color-text)]'"
        >
          PR
          <span
            class="absolute left-2 right-2 -bottom-px h-0.5 rounded-t transition-colors"
            :class="$route.name?.toString().startsWith('project-repo-pulls') || $route.name === 'project-pr-detail'
              ? 'bg-[var(--color-primary)]'
              : 'bg-transparent'"
          />
        </RouterLink>
      </div>

      <div v-if="!branches.length" class="p-12 text-center text-[var(--color-text-faint)] border border-dashed border-[var(--color-border)] rounded-lg">
        空仓库：还没有任何分支。push 第一个提交后再来浏览。
      </div>
      <template v-else>
        <RepoFileBrowser v-if="subTab === 'files'" :repo-id="repoId" :current-ref="currentRef" />
        <CommitList v-else :repo-id="repoId" :current-ref="currentRef" />
      </template>
    </template>

    <UiDialog v-model:open="editOpen" title="编辑仓库">
      <div class="space-y-3">
        <div>
          <label class="block text-xs text-[var(--color-text-faint)] mb-1">仓库名称</label>
          <UiInput v-model="form.name" placeholder="仓库显示名" />
        </div>
        <div>
          <label class="block text-xs text-[var(--color-text-faint)] mb-1">描述</label>
          <UiInput v-model="form.description" placeholder="一句话说明仓库用途" />
        </div>
        <div>
          <label class="block text-xs text-[var(--color-text-faint)] mb-1">默认分支</label>
          <UiInput v-model="form.default_branch" placeholder="main" />
        </div>
        <div class="flex justify-end gap-2 pt-2">
          <UiButton variant="secondary" @click="editOpen = false">取消</UiButton>
          <UiButton variant="primary" :loading="submitting" @click="onSaveEdit">保存</UiButton>
        </div>
      </div>
    </UiDialog>
  </div>
</template>
