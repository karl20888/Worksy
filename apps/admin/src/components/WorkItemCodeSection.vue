<script setup lang="ts">
// 工作项↔代码闭环（Worksy 差异化）：选仓库 → 一键建关联分支 feature/{KEY} → 建关联 PR(带 work_item_id) → 关联提交。
import { computed, onMounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { GitBranchPlus, GitPullRequest, Code2 } from 'lucide-vue-next'
import { UiButton, UiSelect, toast, type SelectOption } from '@/ui'
import { errMsg } from '@/api/client'
import { listRepos, listBranches, createBranch, type RepoListItem } from '@/api/repos'
import { createPull } from '@/api/pulls'
import { useAuthStore } from '@/stores/auth'
import { useProjectStore } from '@/stores/project'
import WorkItemLinkedCommits from './WorkItemLinkedCommits.vue'

const props = defineProps<{ workItemId: number; projectId: number; itemKey: string; title: string }>()
const router = useRouter()

const authStore = useAuthStore()
const projectStore = useProjectStore()
// 与后端 WRITE_ROLES(owner/pm/dev) 对齐：建分支/建 PR 才放行，只读成员仅看关联提交
const canWrite = computed(() => {
  if (authStore.isSuperAdmin) return true
  return ['owner', 'pm', 'dev'].includes(projectStore.myRole ?? '')
})

const repos = ref<RepoListItem[]>([])
const selectedRepoId = ref<number | null>(null)
const branches = ref<string[]>([])
const loading = ref(false)
const busy = ref(false)

const branchName = computed(() => `feature/${props.itemKey}`)
const selectedRepo = computed(() => repos.value.find((r) => r.id === selectedRepoId.value) ?? null)
const branchExists = computed(() => branches.value.includes(branchName.value))
const repoOptions = computed<SelectOption[]>(() =>
  repos.value.map((r) => ({ label: r.name, value: String(r.id) })),
)

async function loadRepos() {
  loading.value = true
  try {
    repos.value = await listRepos(props.projectId)
    if (repos.value.length && selectedRepoId.value === null) {
      selectedRepoId.value = repos.value[0].id
    }
  } catch {
    repos.value = []
  } finally {
    loading.value = false
  }
}

async function loadBranches() {
  if (!selectedRepoId.value) {
    branches.value = []
    return
  }
  try {
    branches.value = (await listBranches(selectedRepoId.value)).branches.map((b) => b.name)
  } catch {
    branches.value = []
  }
}

onMounted(loadRepos)
watch(selectedRepoId, loadBranches)

async function onCreateBranch() {
  if (!selectedRepo.value) return
  busy.value = true
  try {
    await createBranch(selectedRepo.value.id, branchName.value, selectedRepo.value.default_branch)
    toast.success(`已创建分支 ${branchName.value}，push 提交后即可发起 PR`)
    await loadBranches()
  } catch (e) {
    toast.error(errMsg(e, '创建分支失败'))
  } finally {
    busy.value = false
  }
}

async function onCreatePr() {
  if (!selectedRepo.value) return
  busy.value = true
  try {
    const pr = await createPull(selectedRepo.value.id, {
      title: `${props.itemKey} ${props.title}`,
      source_branch: branchName.value,
      target_branch: selectedRepo.value.default_branch,
      work_item_id: props.workItemId,
    })
    toast.success(`已创建 PR #${pr.number}`)
    router.push({
      name: 'project-pr-detail',
      params: { id: props.projectId, repoId: selectedRepo.value.id, prId: pr.id },
    })
  } catch (e) {
    toast.error(errMsg(e, '创建 PR 失败'))
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <section class="bg-[var(--color-surface)] rounded-lg p-4 border border-[var(--color-border)] space-y-3">
    <h4 class="text-sm font-medium m-0 flex items-center gap-1.5 text-[var(--color-text)]">
      <Code2 :size="15" /> 关联代码
    </h4>

    <div v-if="loading" class="text-xs text-[var(--color-text-faint)]">加载中…</div>
    <div v-else-if="repos.length === 0" class="text-xs text-[var(--color-text-faint)]">
      该项目还没有代码仓库。去「代码」tab 新建仓库后即可关联分支/PR。
    </div>
    <template v-else>
      <div class="flex items-center gap-2 flex-wrap">
        <UiSelect
          v-if="repos.length > 1"
          :model-value="String(selectedRepoId ?? '')"
          :options="repoOptions"
          class="min-w-[160px]"
          @update:model-value="(v) => (selectedRepoId = Number(v))"
        />
        <span class="text-xs text-[var(--color-text-faint)]">
          关联分支：<span class="font-mono text-[var(--color-text)]">{{ branchName }}</span>
        </span>
        <div class="flex-1" />
        <template v-if="canWrite">
          <UiButton v-if="!branchExists" variant="secondary" size="sm" :loading="busy" @click="onCreateBranch">
            <GitBranchPlus :size="14" /> 创建关联分支
          </UiButton>
          <UiButton v-else variant="primary" size="sm" :loading="busy" @click="onCreatePr">
            <GitPullRequest :size="14" /> 从该分支建 PR
          </UiButton>
        </template>
        <span v-else class="text-xs text-[var(--color-text-faint)]">仅 owner/pm/dev 可建分支/PR</span>
      </div>
      <p v-if="branchExists" class="text-xs text-[var(--color-text-faint)]">
        分支 <span class="font-mono">{{ branchName }}</span> 已存在，push 提交后点「建 PR」自动带上本工作项关联。
      </p>
    </template>

    <!-- 关联提交 -->
    <WorkItemLinkedCommits :work-item-id="workItemId" />
  </section>
</template>
