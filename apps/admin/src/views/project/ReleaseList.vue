<script setup lang="ts">
// 发布 Release 页：列表（tag/标题/作者/时间/预发布徽章/说明）+ 新建弹窗 + 产物附件（懒加载上传/下载/删除）。
import { computed, onMounted, ref } from 'vue'
import { useRoute } from 'vue-router'
import { Tag as TagIcon, Plus, Trash2, Download, Paperclip, ChevronDown, ChevronRight } from 'lucide-vue-next'
import {
  UiButton, UiDialog, UiInput, UiTextarea, UiSelect, UiBadge, UiAvatar,
  toast, confirmDialog, type SelectOption,
} from '@/ui'
import { errMsg } from '@/api/client'
import { getRepo, listTags, type RepoListItem } from '@/api/repos'
import {
  listReleases, getRelease, createRelease, deleteRelease,
  type ReleaseItem, type ReleaseDetail,
} from '@/api/releases'
import { uploadAttachment, deleteAttachment, downloadAttachment, type Attachment } from '@/api/attachments'
import { useProjectStore } from '@/stores/project'
import { useAuthStore } from '@/stores/auth'
import { relTime } from '@/utils/relTime'
import RichViewer from '@/components/rich/RichViewer.vue'
import RepoTabs from './RepoTabs.vue'

const route = useRoute()
const projectId = computed(() => Number(route.params.id))
const repoId = computed(() => Number(route.params.repoId))

const projectStore = useProjectStore()
const authStore = useAuthStore()
const canWrite = computed(() => {
  if (authStore.isSuperAdmin) return true
  return ['owner', 'pm', 'dev'].includes(projectStore.myRole ?? '')
})

const repo = ref<RepoListItem | null>(null)
const releases = ref<ReleaseItem[]>([])
const loading = ref(false)
const tagOptions = ref<SelectOption[]>([])

async function loadReleases() {
  loading.value = true
  try {
    releases.value = await listReleases(repoId.value)
  } catch (e) {
    toast.error(errMsg(e, '加载发布失败'))
  } finally {
    loading.value = false
  }
}

async function init() {
  repo.value = await getRepo(repoId.value).catch(() => null)
  const tags = await listTags(repoId.value).catch(() => [])
  tagOptions.value = tags.map((t) => ({ label: t.name, value: t.name }))
  await loadReleases()
}
onMounted(init)

// ── 新建发布 ──────────────────────────────────────────
const dialogOpen = ref(false)
const submitting = ref(false)
const form = ref({ tag_name: '', name: '', body: '', is_prerelease: false })

function openCreate() {
  form.value = { tag_name: String(tagOptions.value[0]?.value ?? ''), name: '', body: '', is_prerelease: false }
  dialogOpen.value = true
}

async function onCreate() {
  if (!form.value.tag_name) {
    toast.warning('请选择一个 tag')
    return
  }
  if (!form.value.name.trim()) {
    toast.warning('请填写发布标题')
    return
  }
  submitting.value = true
  try {
    await createRelease(repoId.value, {
      tag_name: form.value.tag_name,
      name: form.value.name.trim(),
      body: form.value.body.trim() || undefined,
      is_prerelease: form.value.is_prerelease,
    })
    toast.success('已发布')
    dialogOpen.value = false
    await loadReleases()
  } catch (e) {
    toast.error(errMsg(e, '发布失败'))
  } finally {
    submitting.value = false
  }
}

async function onDelete(r: ReleaseItem) {
  const ok = await confirmDialog({
    title: '删除发布',
    message: `确定删除发布「${r.name}」（tag ${r.tag_name}）？tag 本身与产物文件保留。`,
    confirmText: '删除',
    type: 'danger',
  })
  if (!ok) return
  try {
    await deleteRelease(r.id)
    toast.success('已删除')
    await loadReleases()
  } catch (e) {
    toast.error(errMsg(e, '删除失败'))
  }
}

// ── 产物附件（懒加载）──────────────────────────────────
const expandedId = ref<number | null>(null)
const detailCache = ref<Record<number, ReleaseDetail>>({})
const detailLoading = ref(false)

async function toggleExpand(r: ReleaseItem) {
  if (expandedId.value === r.id) {
    expandedId.value = null
    return
  }
  expandedId.value = r.id
  if (!detailCache.value[r.id]) {
    detailLoading.value = true
    try {
      detailCache.value[r.id] = await getRelease(r.id)
    } catch (e) {
      toast.error(errMsg(e, '加载产物失败'))
      expandedId.value = null
    } finally {
      detailLoading.value = false
    }
  }
}

// 同一时刻只展开一个 release（expandedId 保证），故全局共用一个 file input + 记录目标 release
const uploadInput = ref<HTMLInputElement | null>(null)
const uploadTarget = ref<number | null>(null)
function pickFile(releaseId: number) {
  uploadTarget.value = releaseId
  uploadInput.value?.click()
}
async function onUpload(e: Event) {
  const input = e.target as HTMLInputElement
  const file = input.files?.[0]
  const releaseId = uploadTarget.value
  if (!file || releaseId == null) {
    input.value = ''
    return
  }
  try {
    await uploadAttachment('release', releaseId, file)
    detailCache.value[releaseId] = await getRelease(releaseId)
    const idx = releases.value.findIndex((x) => x.id === releaseId)
    if (idx >= 0) releases.value[idx].asset_count = detailCache.value[releaseId].assets.length
    toast.success('已上传产物')
  } catch (err) {
    toast.error(errMsg(err, '上传失败'))
  } finally {
    input.value = ''
  }
}

async function onDeleteAsset(releaseId: number, a: Attachment) {
  const ok = await confirmDialog({
    title: '删除产物',
    message: `确定删除产物「${a.filename}」？`,
    confirmText: '删除',
    type: 'danger',
  })
  if (!ok) return
  try {
    await deleteAttachment(a.id)
    detailCache.value[releaseId] = await getRelease(releaseId)
    const idx = releases.value.findIndex((x) => x.id === releaseId)
    if (idx >= 0) releases.value[idx].asset_count = detailCache.value[releaseId].assets.length
    toast.success('已删除产物')
  } catch (e) {
    toast.error(errMsg(e, '删除失败'))
  }
}

async function download(a: Attachment) {
  try {
    await downloadAttachment(a.id, a.filename)
  } catch (e) {
    toast.error(errMsg(e, '下载失败'))
  }
}

function fmtSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`
}
</script>

<template>
  <div class="space-y-4">
    <RepoTabs
      :project-id="projectId"
      :repo-id="repoId"
      :repo-name="repo?.name"
      :repo-slug="repo?.slug"
      active="releases"
    >
      <template #actions>
        <UiButton v-if="canWrite" variant="primary" size="sm" @click="openCreate">
          <Plus :size="14" /> 新建发布
        </UiButton>
      </template>
    </RepoTabs>

    <div v-if="loading" class="text-sm text-[var(--color-text-faint)] py-8 text-center">加载中…</div>
    <div
      v-else-if="releases.length === 0"
      class="text-sm text-[var(--color-text-faint)] py-12 text-center"
    >
      还没有发布。给某个 tag 建一个 Release，团队就能看到版本说明、下载产物啦～
    </div>

    <div
      v-for="r in releases"
      :key="r.id"
      class="border border-[var(--color-border)] rounded-lg bg-[var(--color-surface)] overflow-hidden"
    >
      <div class="p-4 space-y-2">
        <div class="flex items-center gap-2 flex-wrap">
          <TagIcon :size="15" class="text-[var(--color-text-muted)]" />
          <span class="font-mono text-sm text-[var(--color-text-muted)]">{{ r.tag_name }}</span>
          <span class="text-base font-semibold text-[var(--color-text)]">{{ r.name }}</span>
          <UiBadge v-if="r.is_prerelease" variant="warning" size="sm">预发布</UiBadge>
          <div class="flex-1" />
          <UiButton
            v-if="canWrite"
            variant="ghost"
            size="sm"
            class="!text-[var(--color-danger)]"
            @click="onDelete(r)"
          >
            <Trash2 :size="14" />
          </UiButton>
        </div>

        <div class="flex items-center gap-2 text-xs text-[var(--color-text-faint)]">
          <UiAvatar
            v-if="r.author"
            :name="r.author.display_name"
            :src="r.author.avatar_url ?? undefined"
            :size="18"
          />
          <span>{{ r.author?.display_name ?? '未知' }}</span>
          <span>· 发布于 {{ relTime(r.created_at) }}</span>
        </div>

        <RichViewer v-if="r.body" :model-value="r.body" class="pt-1" />

        <!-- 产物附件展开 -->
        <button
          class="flex items-center gap-1 text-xs text-[var(--color-text-muted)] hover:text-[var(--color-primary)] cursor-pointer pt-1"
          @click="toggleExpand(r)"
        >
          <component :is="expandedId === r.id ? ChevronDown : ChevronRight" :size="14" />
          <Paperclip :size="12" /> 产物 {{ r.asset_count }}
        </button>
      </div>

      <div
        v-if="expandedId === r.id"
        class="border-t border-[var(--color-border)] bg-[var(--color-surface-soft)] p-4 space-y-2"
      >
        <div v-if="detailLoading && !detailCache[r.id]" class="text-xs text-[var(--color-text-faint)]">加载中…</div>
        <template v-else>
          <div
            v-for="a in detailCache[r.id]?.assets ?? []"
            :key="a.id"
            class="flex items-center gap-2 px-2 py-1.5 rounded bg-[var(--color-surface)] border border-[var(--color-border)]"
          >
            <Paperclip :size="13" class="text-[var(--color-text-muted)] shrink-0" />
            <span class="text-sm text-[var(--color-text)] flex-1 truncate">{{ a.filename }}</span>
            <span class="text-xs text-[var(--color-text-faint)] shrink-0">{{ fmtSize(a.size_bytes) }}</span>
            <UiButton variant="ghost" size="sm" @click="download(a)"><Download :size="13" /></UiButton>
            <UiButton
              v-if="canWrite"
              variant="ghost"
              size="sm"
              class="!text-[var(--color-danger)]"
              @click="onDeleteAsset(r.id, a)"
            >
              <Trash2 :size="13" />
            </UiButton>
          </div>
          <div
            v-if="(detailCache[r.id]?.assets.length ?? 0) === 0"
            class="text-xs text-[var(--color-text-faint)]"
          >
            还没有产物文件。
          </div>

          <div v-if="canWrite" class="pt-1">
            <UiButton variant="secondary" size="sm" @click="pickFile(r.id)">
              <Plus :size="13" /> 上传产物
            </UiButton>
          </div>
        </template>
      </div>
    </div>

    <!-- 全局共用的产物上传 input（同时只展开一个 release，故单实例即可） -->
    <input ref="uploadInput" type="file" class="hidden" @change="onUpload" />

    <!-- 新建发布弹窗 -->
    <UiDialog v-model:open="dialogOpen" title="新建发布">
      <div class="space-y-3">
        <div class="space-y-1">
          <label class="block text-xs text-[var(--color-text-faint)]">关联 tag</label>
          <UiSelect
            v-if="tagOptions.length"
            v-model="form.tag_name"
            :options="tagOptions"
            class="w-full"
          />
          <p v-else class="text-xs text-[var(--color-danger)]">
            该仓库还没有 tag。请先 push 一个 tag（git tag vX.Y.Z && git push --tags）再来发布。
          </p>
        </div>
        <div class="space-y-1">
          <label class="block text-xs text-[var(--color-text-faint)]">发布标题</label>
          <UiInput v-model="form.name" placeholder="如 v1.2.0 正式版" />
        </div>
        <div class="space-y-1">
          <label class="block text-xs text-[var(--color-text-faint)]">发布说明（Markdown，可选）</label>
          <UiTextarea v-model="form.body" :rows="6" placeholder="本次更新内容、已知问题、升级提示…" />
        </div>
        <label class="flex items-center gap-2 text-sm text-[var(--color-text)] cursor-pointer">
          <input v-model="form.is_prerelease" type="checkbox" class="accent-[var(--color-primary)]" />
          标记为预发布（beta/rc 等非正式版）
        </label>
      </div>
      <template #footer>
        <UiButton variant="ghost" @click="dialogOpen = false">取消</UiButton>
        <UiButton variant="primary" :loading="submitting" :disabled="!tagOptions.length" @click="onCreate">
          发布
        </UiButton>
      </template>
    </UiDialog>
  </div>
</template>
