<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { Loader2, Pencil, Trash2, Copy } from 'lucide-vue-next'
import { UiTabs, UiButton, UiDialog, UiInput, toast, confirmDialog } from '@/ui'
import { errMsg } from '@/api/client'
import {
  listBranches, listTags, getRepo, updateRepo, deleteRepo, getReadme, getRepoOverview,
  getLanguages, getContributors,
  type BranchItem, type TagItem, type RepoListItem, type RepoReadme, type RepoOverview,
  type LanguageStat, type Contributor,
} from '@/api/repos'
import { useProjectStore } from '@/stores/project'
import { useAuthStore } from '@/stores/auth'
import { GitBranch, Tag as TagIcon, GitCommitHorizontal } from 'lucide-vue-next'
import { UiAvatar } from '@/ui'
import { relTime } from '@/utils/relTime'
import RichViewer from '@/components/rich/RichViewer.vue'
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
const tags = ref<TagItem[]>([])
const currentRef = ref('')
const loading = ref(false)
const subTab = ref('files')

const SUB_TABS = [
  { value: 'files', label: '代码' },
  { value: 'commits', label: '提交' },
]

// ── clone 地址（HTTP + PAT） ──────────────────────────
const cloneUrl = computed(() => {
  const key = projectStore.current?.key
  const slug = repo.value?.slug
  if (!key || !slug) return ''
  return `${window.location.origin}/git/${key}/${slug}.git`
})
async function copyClone() {
  if (!cloneUrl.value) return
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(cloneUrl.value)
    } else {
      const ta = document.createElement('textarea')
      ta.value = cloneUrl.value
      ta.style.position = 'fixed'
      ta.style.opacity = '0'
      document.body.appendChild(ta)
      ta.select()
      document.execCommand('copy')
      document.body.removeChild(ta)
    }
    toast.success('clone 地址已复制')
  } catch {
    toast.error('复制失败，请手动复制')
  }
}

const overview = ref<RepoOverview | null>(null)
const languages = ref<LanguageStat[]>([])
const contributors = ref<Contributor[]>([])
async function loadOverview() {
  try {
    overview.value = await getRepoOverview(repoId.value)
  } catch {
    overview.value = null
  }
  getLanguages(repoId.value).then((l) => (languages.value = l)).catch(() => (languages.value = []))
  getContributors(repoId.value).then((c) => (contributors.value = c)).catch(() => (contributors.value = []))
}

// 语言占比条配色（按降序取色）
const LANG_COLORS = ['#3178c6', '#dea584', '#41b883', '#f1e05a', '#e34c26', '#563d7c', '#b07219', '#89e051']
const topLanguages = computed(() => languages.value.slice(0, 6))

const readme = ref<RepoReadme | null>(null)
async function loadReadme() {
  if (!currentRef.value) {
    readme.value = null
    return
  }
  try {
    readme.value = await getReadme(repoId.value, currentRef.value)
  } catch {
    readme.value = null
  }
}

async function init() {
  loading.value = true
  try {
    repo.value = await getRepo(repoId.value)
    const b = await listBranches(repoId.value)
    branches.value = b.branches
    tags.value = await listTags(repoId.value).catch(() => [])
    void loadOverview()
    // 置 currentRef 触发下方 watch 加载 README（避免与手动调用重复请求）
    currentRef.value = b.default_branch
  } finally {
    loading.value = false
  }
}
onMounted(init)

// 切换 ref 后重载 README（文件浏览/提交列表各自 watch props 自重载）
watch(currentRef, loadReadme)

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
          :tags="tags"
        />
        <UiButton v-if="canWrite" variant="ghost" size="sm" @click="openEdit">
          <Pencil :size="14" /> 编辑
        </UiButton>
        <UiButton v-if="canWrite" variant="ghost" size="sm" class="!text-[var(--color-danger)]" @click="onDelete">
          <Trash2 :size="14" /> 删除
        </UiButton>
      </div>

      <!-- 描述 + 统计条（GitHub 风格） -->
      <p v-if="repo?.description" class="text-sm text-[var(--color-text-muted)]">{{ repo.description }}</p>
      <div v-if="overview" class="flex items-center gap-4 text-xs text-[var(--color-text-muted)] flex-wrap">
        <span class="inline-flex items-center gap-1"><GitBranch :size="13" /> {{ overview.branch_count }} 分支</span>
        <span class="inline-flex items-center gap-1"><TagIcon :size="13" /> {{ overview.tag_count }} 标签</span>
        <span class="inline-flex items-center gap-1">
          <GitCommitHorizontal :size="13" /> {{ overview.commit_count }}{{ overview.commit_count_capped ? '+' : '' }} 提交
        </span>
        <span v-if="overview.last_commit" class="text-[var(--color-text-faint)]">
          最后更新 {{ relTime(overview.last_commit.committed_at) }}
        </span>
      </div>

      <!-- 语言占比条 -->
      <div v-if="topLanguages.length" class="space-y-1">
        <div class="flex h-2 rounded-full overflow-hidden">
          <span
            v-for="(l, i) in topLanguages"
            :key="l.lang"
            :style="{ width: l.percent + '%', background: LANG_COLORS[i % LANG_COLORS.length] }"
            :title="`${l.lang} ${l.percent.toFixed(1)}%`"
          />
        </div>
        <div class="flex flex-wrap gap-x-3 gap-y-0.5 text-xs text-[var(--color-text-faint)]">
          <span v-for="(l, i) in topLanguages" :key="l.lang" class="inline-flex items-center gap-1">
            <span class="w-2 h-2 rounded-full" :style="{ background: LANG_COLORS[i % LANG_COLORS.length] }" />
            {{ l.lang }} {{ l.percent.toFixed(1) }}%
          </span>
        </div>
      </div>

      <!-- 贡献者 -->
      <div v-if="contributors.length" class="flex items-center gap-2 text-xs text-[var(--color-text-faint)]">
        <span>贡献者 {{ contributors.length }}</span>
        <div class="flex items-center -space-x-1">
          <UiAvatar
            v-for="c in contributors.slice(0, 8)"
            :key="c.author_email"
            :name="c.author_user?.display_name ?? c.author_name"
            :src="c.author_user?.avatar_url ?? null"
            :size="22"
            :title="`${c.author_user?.display_name ?? c.author_name} · ${c.commits} 次提交`"
            class="ring-2 ring-[var(--color-surface)]"
          />
        </div>
      </div>

      <!-- clone 地址 -->
      <div v-if="cloneUrl" class="space-y-1">
        <div class="flex items-center gap-2 text-sm">
          <span class="text-[var(--color-text-faint)] shrink-0">HTTP</span>
          <code class="flex-1 truncate font-mono text-xs bg-[var(--color-surface-soft)] px-2 py-1.5 rounded border border-[var(--color-border)]">{{ cloneUrl }}</code>
          <UiButton variant="ghost" size="sm" @click="copyClone"><Copy :size="14" /> 复制</UiButton>
        </div>
        <p class="text-xs text-[var(--color-text-faint)]">
          clone/push 时用户名任意，密码填
          <RouterLink to="/settings/git-tokens" class="text-[var(--color-primary)] hover:underline">个人访问令牌</RouterLink>。
        </p>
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

        <!-- README：仅代码 tab 且存在时渲染 -->
        <div
          v-if="readme && subTab === 'files'"
          class="mt-4 border border-[var(--color-border)] rounded-lg bg-[var(--color-surface)] overflow-hidden"
        >
          <div class="px-4 py-2 border-b border-[var(--color-border)] text-xs font-mono text-[var(--color-text-muted)] bg-[var(--color-surface-soft)]">
            {{ readme.path }}
          </div>
          <div class="p-5">
            <RichViewer :model-value="readme.content" />
          </div>
        </div>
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
