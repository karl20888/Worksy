<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { GitPullRequest, Plus, RefreshCw } from 'lucide-vue-next'
import { UiButton, UiInput, UiTextarea, UiDialog, UiSelect, toast } from '@/ui'
import type { SelectOption } from '@/ui'
import { listPulls, createPull, type PrListItem, type PrStatus } from '@/api/pulls'
import { listBranches, type BranchItem } from '@/api/repos'
import { errMsg } from '@/api/client'
import { relTime } from '@/utils/relTime'

const route = useRoute()
const router = useRouter()
const repoId = computed(() => Number(route.params.repoId))

const statusFilter = ref<PrStatus | ''>('open')
const list = ref<PrListItem[]>([])
const loading = ref(false)
const hasMore = ref(false)
const page = ref(1)

const showCreate = ref(false)
const branches = ref<BranchItem[]>([])
const form = ref({ title: '', description: '', source_branch: '', target_branch: '' })
const creating = ref(false)

const STATUS_TABS: { value: PrStatus | ''; label: string }[] = [
  { value: 'open', label: '进行中' },
  { value: 'merged', label: '已合并' },
  { value: 'closed', label: '已关闭' },
  { value: '', label: '全部' },
]

const branchOptions = computed<SelectOption[]>(() =>
  branches.value.map((b) => ({ label: b.name, value: b.name })),
)

async function refresh() {
  loading.value = true
  try {
    const res = await listPulls(repoId.value, {
      status: statusFilter.value || undefined,
      page: page.value,
    })
    list.value = page.value === 1 ? res.items : [...list.value, ...res.items]
    hasMore.value = res.has_more
  } finally {
    loading.value = false
  }
}

function switchStatus(s: PrStatus | '') {
  statusFilter.value = s
  page.value = 1
  refresh()
}

async function openCreate() {
  branches.value = (await listBranches(repoId.value)).branches
  const def = branches.value.find((b) => b.is_default)?.name ?? branches.value[0]?.name ?? 'main'
  form.value = { title: '', description: '', source_branch: '', target_branch: def }
  showCreate.value = true
}

async function submitCreate() {
  if (!form.value.title.trim()) return toast.error('请填写标题')
  if (!form.value.source_branch) return toast.error('请选择源分支')
  if (form.value.source_branch === form.value.target_branch)
    return toast.error('源分支与目标分支不能相同')
  creating.value = true
  try {
    const pr = await createPull(repoId.value, {
      title: form.value.title.trim(),
      description: form.value.description.trim() || undefined,
      source_branch: form.value.source_branch,
      target_branch: form.value.target_branch || undefined,
    })
    showCreate.value = false
    toast.success(`已创建 PR #${pr.number}`)
    router.push({
      name: 'project-pr-detail',
      params: { id: route.params.id, repoId: repoId.value, prId: pr.id },
    })
  } catch (e) {
    toast.error(errMsg(e, '创建失败'))
  } finally {
    creating.value = false
  }
}

function gotoDetail(pr: PrListItem) {
  router.push({
    name: 'project-pr-detail',
    params: { id: route.params.id, repoId: repoId.value, prId: pr.id },
  })
}

const statusColor = (s: PrStatus) =>
  s === 'open' ? 'text-green-600' : s === 'merged' ? 'text-purple-600' : 'text-gray-400'

onMounted(refresh)
</script>

<template>
  <div class="space-y-4">
    <div class="flex items-center justify-between">
      <div class="flex gap-1">
        <button
          v-for="t in STATUS_TABS"
          :key="t.value"
          class="px-3 py-1 rounded text-sm"
          :class="statusFilter === t.value ? 'bg-indigo-600 text-white' : 'bg-gray-100 text-gray-600'"
          @click="switchStatus(t.value)"
        >
          {{ t.label }}
        </button>
      </div>
      <div class="flex gap-2">
        <UiButton variant="ghost" size="sm" @click="page = 1; refresh()">
          <RefreshCw class="w-4 h-4" />
        </UiButton>
        <UiButton size="sm" @click="openCreate">
          <Plus class="w-4 h-4 mr-1" /> 新建 PR
        </UiButton>
      </div>
    </div>

    <div v-if="loading && !list.length" class="text-gray-400 text-sm py-8 text-center">加载中…</div>
    <div v-else-if="!list.length" class="text-gray-400 text-sm py-8 text-center">暂无 PR</div>
    <ul v-else class="divide-y border rounded">
      <li
        v-for="pr in list"
        :key="pr.id"
        class="flex items-center gap-3 px-4 py-3 hover:bg-gray-50 cursor-pointer"
        @click="gotoDetail(pr)"
      >
        <GitPullRequest class="w-4 h-4 shrink-0" :class="statusColor(pr.status)" />
        <div class="min-w-0 flex-1">
          <div class="truncate">
            <span class="text-gray-400 mr-1">#{{ pr.number }}</span>{{ pr.title }}
          </div>
          <div class="text-xs text-gray-400 flex items-center gap-2 flex-wrap mt-0.5">
            <span>{{ pr.source_branch }} → {{ pr.target_branch }}</span>
            <span v-if="pr.commit_count != null">· {{ pr.commit_count }} commits</span>
            <span>· 更新于 {{ relTime(pr.updated_at) }}</span>
          </div>
        </div>
        <!-- 审批状态徽章 -->
        <span v-if="pr.review_summary.approved" class="text-xs text-emerald-600 shrink-0">✓{{ pr.review_summary.approved }}</span>
        <span v-if="pr.review_summary.changes_requested" class="text-xs text-amber-600 shrink-0">⚠{{ pr.review_summary.changes_requested }}</span>
        <span class="text-xs shrink-0" :class="statusColor(pr.status)">{{ pr.status }}</span>
      </li>
    </ul>

    <div v-if="hasMore" class="text-center">
      <UiButton variant="ghost" size="sm" @click="page++; refresh()">加载更多</UiButton>
    </div>

    <UiDialog :open="showCreate" title="新建 Pull Request" @update:open="showCreate = $event">
      <div class="space-y-3">
        <UiInput v-model="form.title" placeholder="标题" />
        <UiTextarea v-model="form.description" placeholder="描述（可选）" :rows="3" />
        <div class="flex gap-2 items-center text-sm">
          <UiSelect v-model="form.source_branch" :options="branchOptions" placeholder="源分支" class="flex-1" />
          <span>→</span>
          <UiSelect v-model="form.target_branch" :options="branchOptions" placeholder="目标分支" class="flex-1" />
        </div>
        <div class="flex justify-end gap-2 pt-2">
          <UiButton variant="ghost" size="sm" @click="showCreate = false">取消</UiButton>
          <UiButton size="sm" :disabled="creating" @click="submitCreate">创建</UiButton>
        </div>
      </div>
    </UiDialog>
  </div>
</template>
