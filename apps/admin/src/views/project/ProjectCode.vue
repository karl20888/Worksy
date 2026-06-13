<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { RefreshCw, GitBranch, Loader2, FolderGit2, Plus } from 'lucide-vue-next'
import { UiButton, UiInput, UiDialog, toast } from '@/ui'
import { errMsg } from '@/api/client'
import { listRepos, createRepo, type RepoListItem } from '@/api/repos'
import { useProjectStore } from '@/stores/project'
import { useAuthStore } from '@/stores/auth'

function relTime(iso: string): string {
  const t = new Date(iso).getTime()
  if (!Number.isFinite(t)) return ''
  const sec = Math.floor((Date.now() - t) / 1000)
  if (sec < 60) return '刚刚'
  const min = Math.floor(sec / 60)
  if (min < 60) return `${min} 分钟前`
  const h = Math.floor(min / 60)
  if (h < 24) return `${h} 小时前`
  const d = Math.floor(h / 24)
  if (d < 30) return `${d} 天前`
  const mo = Math.floor(d / 30)
  if (mo < 12) return `${mo} 个月前`
  return `${Math.floor(mo / 12)} 年前`
}

const route = useRoute()
const router = useRouter()
const projectId = computed(() => Number(route.params.id))

const projectStore = useProjectStore()
const authStore = useAuthStore()
// 仓库写权限：owner/pm/dev（对齐后端 repos WRITE_ROLES），超管放行
const canWrite = computed(() => {
  if (authStore.isSuperAdmin) return true
  return ['owner', 'pm', 'dev'].includes(projectStore.myRole ?? '')
})

const list = ref<RepoListItem[]>([])
const loading = ref(false)

async function refresh() {
  loading.value = true
  try {
    list.value = await listRepos(projectId.value)
  } finally {
    loading.value = false
  }
}
onMounted(refresh)

function openRepo(r: RepoListItem) {
  router.push({ name: 'project-repo-detail', params: { id: projectId.value, repoId: r.id } })
}

// ── 新建仓库 ──────────────────────────────────────────
const dialogOpen = ref(false)
const submitting = ref(false)
const form = ref({ slug: '', name: '', description: '', default_branch: 'main' })

function openCreate() {
  form.value = { slug: '', name: '', description: '', default_branch: 'main' }
  dialogOpen.value = true
}

// slug 实时校验：1-64 位小写字母/数字/连字符，不以连字符首尾（对齐后端 is_valid_slug）
const slugValid = computed(() => /^[a-z0-9](?:[a-z0-9-]{0,62}[a-z0-9])?$/.test(form.value.slug))

async function onSubmit() {
  if (!form.value.name.trim()) {
    toast.warning('请填写仓库名称')
    return
  }
  if (!slugValid.value) {
    toast.warning('slug 须为 1-64 位小写字母/数字/连字符，且不以连字符首尾')
    return
  }
  submitting.value = true
  try {
    const repo = await createRepo(projectId.value, {
      slug: form.value.slug.trim(),
      name: form.value.name.trim(),
      description: form.value.description.trim() || undefined,
      default_branch: form.value.default_branch.trim() || undefined,
    })
    dialogOpen.value = false
    toast.success('仓库已创建')
    await refresh()
    openRepo(repo)
  } catch (e) {
    toast.error(errMsg(e, '创建仓库失败'))
  } finally {
    submitting.value = false
  }
}
</script>

<template>
  <div class="p-6 space-y-4">
    <div class="flex items-center gap-2">
      <h2 class="text-lg font-semibold text-[var(--color-text)]">代码仓库</h2>
      <div class="flex-1" />
      <UiButton variant="secondary" size="sm" :loading="loading" @click="refresh">
        <RefreshCw :size="14" /> 刷新
      </UiButton>
      <UiButton v-if="canWrite" variant="primary" size="sm" @click="openCreate">
        <Plus :size="14" /> 新建仓库
      </UiButton>
    </div>

    <div v-if="loading && list.length === 0" class="p-12 text-center text-[var(--color-text-faint)]">
      <Loader2 class="inline-block animate-spin mr-1" :size="16" /> 加载中…
    </div>
    <div
      v-else-if="list.length === 0"
      class="p-12 text-center text-[var(--color-text-faint)] border border-dashed border-[var(--color-border)] rounded-lg bg-[var(--color-surface-soft)]"
    >
      <p>暂无仓库。</p>
      <p v-if="canWrite" class="mt-1">
        点击右上角「新建仓库」创建，或用 git 客户端 clone/push 既有仓库。
      </p>
      <p v-else class="mt-1">请联系项目 Owner / PM / 开发创建仓库。</p>
    </div>
    <div v-else class="grid grid-cols-1 sm:grid-cols-2 md:grid-cols-3 gap-4">
      <div
        v-for="r in list"
        :key="r.id"
        class="group bg-[var(--color-surface)] rounded-xl border border-[var(--color-border)] p-4 cursor-pointer transition-all duration-200 hover:border-[var(--color-primary)] hover:shadow-[var(--shadow-lg)]"
        @click="openRepo(r)"
      >
        <div class="flex items-center gap-2">
          <FolderGit2 :size="18" class="text-[var(--color-primary)]" />
          <span class="font-semibold text-[var(--color-text)] truncate">{{ r.name }}</span>
        </div>
        <div class="font-mono text-xs text-[var(--color-text-muted)] mt-1">{{ r.slug }}</div>
        <div v-if="r.description" class="text-sm text-[var(--color-text-muted)] mt-2 line-clamp-2">
          {{ r.description }}
        </div>
        <div class="flex items-center gap-1 text-xs text-[var(--color-text-faint)] mt-3">
          <GitBranch :size="12" /> {{ r.default_branch }}
        </div>
        <!-- 最后提交（GitHub 风格信息密度） -->
        <div
          v-if="r.last_commit"
          class="mt-2 pt-2 border-t border-[var(--color-border)] text-xs text-[var(--color-text-faint)]"
        >
          <div class="truncate">{{ r.last_commit.summary }}</div>
          <div class="mt-0.5">
            {{ r.last_commit.author_user?.display_name ?? r.last_commit.author_name }}
            · {{ relTime(r.last_commit.committed_at) }}
          </div>
        </div>
        <div v-else class="mt-2 pt-2 border-t border-[var(--color-border)] text-xs text-[var(--color-text-faint)] italic">
          空仓库
        </div>
      </div>
    </div>

    <UiDialog v-model:open="dialogOpen" title="新建仓库">
      <div class="space-y-3">
        <div>
          <label class="block text-xs text-[var(--color-text-faint)] mb-1">仓库名称</label>
          <UiInput v-model="form.name" placeholder="如 前端主仓" />
        </div>
        <div>
          <label class="block text-xs text-[var(--color-text-faint)] mb-1">slug（URL 标识，建后不可改）</label>
          <UiInput v-model="form.slug" placeholder="如 web-main" />
          <p
            v-if="form.slug && !slugValid"
            class="text-xs text-[var(--color-danger)] mt-1"
          >
            须为 1-64 位小写字母/数字/连字符，且不以连字符首尾
          </p>
        </div>
        <div>
          <label class="block text-xs text-[var(--color-text-faint)] mb-1">描述（可选）</label>
          <UiInput v-model="form.description" placeholder="一句话说明仓库用途" />
        </div>
        <div>
          <label class="block text-xs text-[var(--color-text-faint)] mb-1">默认分支</label>
          <UiInput v-model="form.default_branch" placeholder="main" />
        </div>
        <div class="flex justify-end gap-2 pt-2">
          <UiButton variant="secondary" @click="dialogOpen = false">取消</UiButton>
          <UiButton variant="primary" :loading="submitting" @click="onSubmit">创建</UiButton>
        </div>
      </div>
    </UiDialog>
  </div>
</template>
