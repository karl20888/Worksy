<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue'
import { toast, confirmDialog } from '@/ui'
import { Loader2, Plus, Search } from 'lucide-vue-next'
import { useProjectStore } from '@/stores/project'
import {
  addMember,
  removeMember,
  ROLE_LABELS,
  searchUsers,
  updateMemberRole,
  type UserBrief,
} from '@/api/members'
import type { ProjectRole } from '@/api/projects'
import { UiAvatar, UiBadge, UiButton, UiDialog, UiSelect, type SelectOption } from '@/ui'

const store = useProjectStore()
const dialogOpen = ref(false)
const submitting = ref(false)

const form = reactive({
  user_id: null as number | null,
  role: 'dev' as ProjectRole,
})

const searchQ = ref('')
const candidates = ref<UserBrief[]>([])
const searchLoading = ref(false)

async function loadCandidates(q?: string) {
  searchLoading.value = true
  try {
    const all = await searchUsers(q)
    const memberIds = new Set(store.members.map((m) => m.user_id))
    candidates.value = all.filter((u) => !memberIds.has(u.id))
  } finally {
    searchLoading.value = false
  }
}

let searchTimer: ReturnType<typeof setTimeout> | null = null
function onSearchInput(e: Event) {
  searchQ.value = (e.target as HTMLInputElement).value
  if (searchTimer) clearTimeout(searchTimer)
  searchTimer = setTimeout(() => loadCandidates(searchQ.value || undefined), 250)
}

function openDialog() {
  form.user_id = null
  form.role = 'dev'
  searchQ.value = ''
  candidates.value = []
  dialogOpen.value = true
  loadCandidates()
}

async function onAdd() {
  if (!store.current || !form.user_id) return
  submitting.value = true
  try {
    await addMember(store.current.id, { user_id: form.user_id, role: form.role })
    toast.success('已添加成员')
    dialogOpen.value = false
    await store.reloadMembers()
  } finally {
    submitting.value = false
  }
}

async function onRoleChange(userId: number, role: ProjectRole) {
  if (!store.current) return
  try {
    await updateMemberRole(store.current.id, userId, role)
    toast.success('已更新角色')
    await store.reloadMembers()
  } catch {
    await store.reloadMembers()
  }
}

async function onRemove(userId: number, displayName: string) {
  if (!store.current) return
  if (!(await confirmDialog({ message: `确认移除成员「${displayName}」？`, type: 'danger' }))) return
  await removeMember(store.current.id, userId)
  toast.success('已移除')
  await store.reloadMembers()
}

watch(
  () => store.members.length,
  () => {
    if (dialogOpen.value) loadCandidates(searchQ.value || undefined)
  },
)

const ROLES: ProjectRole[] = ['owner', 'pm', 'dev', 'qa', 'po', 'guest']

const ROLE_OPTIONS = computed<SelectOption[]>(() =>
  ROLES.filter((r) => r !== 'owner').map((r) => ({ value: r, label: ROLE_LABELS[r] })),
)

const ROLE_OPTIONS_FORM: SelectOption[] = ROLES
  .filter((r) => r !== 'owner')
  .map((r) => ({ value: r, label: ROLE_LABELS[r] }))
</script>

<template>
  <div class="flex flex-col gap-3">
    <div class="flex justify-between items-center">
      <h3 class="m-0 text-lg font-bold text-[var(--color-text)]">成员</h3>
      <UiButton v-if="store.canManage" variant="primary" @click="openDialog">
        <Plus :size="14" />
        添加成员
      </UiButton>
    </div>

    <div class="rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] overflow-hidden">
      <table class="w-full text-sm border-collapse">
        <thead class="bg-[var(--color-surface-soft)]">
          <tr class="text-left text-[12px] font-semibold text-[var(--color-text-muted)]">
            <th class="px-3 py-2.5">成员</th>
            <th class="px-3 py-2.5 w-[180px]">角色</th>
            <th class="px-3 py-2.5 w-[180px]">加入时间</th>
            <th class="px-3 py-2.5 w-[100px] text-right">操作</th>
          </tr>
        </thead>
        <tbody>
          <tr
            v-for="row in store.members"
            :key="row.user_id"
            class="border-t border-[var(--color-border)] transition-colors hover:bg-[var(--color-surface-soft)]"
          >
            <td class="px-3 py-2.5">
              <div class="flex items-center gap-2.5">
                <UiAvatar :name="row.display_name" :src="row.avatar_url" :size="32" />
                <div>
                  <div class="font-medium text-[var(--color-text)]">{{ row.display_name }}</div>
                  <div class="text-xs text-[var(--color-text-muted)]">
                    @{{ row.username }} · {{ row.email }}
                  </div>
                </div>
              </div>
            </td>
            <td class="px-3 py-2.5">
              <div v-if="store.isOwner && row.role !== 'owner'" class="w-[140px]">
                <UiSelect
                  :model-value="row.role"
                  :options="ROLE_OPTIONS"
                  size="sm"
                  @update:model-value="(v) => v && onRoleChange(row.user_id, v as ProjectRole)"
                />
              </div>
              <UiBadge v-else :variant="row.role === 'owner' ? 'danger' : 'default'">
                {{ ROLE_LABELS[row.role as ProjectRole] }}
              </UiBadge>
            </td>
            <td class="px-3 py-2.5 text-[var(--color-text-muted)]">
              {{ new Date(row.joined_at).toLocaleString() }}
            </td>
            <td class="px-3 py-2.5 text-right">
              <button
                v-if="store.isOwner && row.role !== 'owner'"
                type="button"
                class="text-[var(--color-danger)] hover:underline cursor-pointer"
                @click="onRemove(row.user_id, row.display_name)"
              >
                移除
              </button>
            </td>
          </tr>
        </tbody>
      </table>
    </div>

    <UiDialog v-model:open="dialogOpen" title="添加成员" :width="440">
      <div class="flex flex-col gap-4">
        <div>
          <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
            选择用户
          </label>
          <div class="relative">
            <Search :size="14" class="absolute left-2.5 top-1/2 -translate-y-1/2 text-[var(--color-text-faint)]" />
            <input
              :value="searchQ"
              placeholder="搜索用户名 / 邮箱 / 显示名"
              class="w-full h-9 pl-8 pr-2.5 text-sm rounded-md bg-[var(--color-surface)] text-[var(--color-text)]
                     border border-[var(--color-border)] outline-none transition-colors
                     placeholder:text-[var(--color-text-faint)]
                     focus:border-[var(--color-primary)] focus:ring-2 focus:ring-[var(--color-primary)]/20"
              @input="onSearchInput"
            />
          </div>

          <div
            class="mt-2 max-h-[220px] overflow-y-auto rounded-md border border-[var(--color-border)] bg-[var(--color-surface)]"
          >
            <div v-if="searchLoading" class="flex items-center gap-1.5 px-3 py-3 text-sm text-[var(--color-text-muted)]">
              <Loader2 :size="14" class="animate-spin" />
              搜索中…
            </div>
            <div v-else-if="candidates.length === 0" class="px-3 py-4 text-sm text-[var(--color-text-faint)] text-center">
              没有匹配的用户
            </div>
            <button
              v-for="u in candidates"
              :key="u.id"
              type="button"
              class="flex items-center gap-2.5 w-full text-left px-3 py-2 transition-colors cursor-pointer
                     hover:bg-[var(--color-surface-soft)]"
              :class="form.user_id === u.id && 'bg-[var(--color-primary-soft)]'"
              @click="form.user_id = u.id"
            >
              <UiAvatar :name="u.display_name" :src="u.avatar_url" :size="26" />
              <div class="flex-1 min-w-0">
                <div class="text-sm font-medium text-[var(--color-text)] truncate">{{ u.display_name }}</div>
                <div class="text-xs text-[var(--color-text-muted)] truncate">
                  @{{ u.username }} · {{ u.email }}
                </div>
              </div>
            </button>
          </div>
        </div>

        <div>
          <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">角色</label>
          <UiSelect v-model="form.role" :options="ROLE_OPTIONS_FORM" />
        </div>
      </div>

      <template #footer>
        <UiButton variant="secondary" @click="dialogOpen = false">取消</UiButton>
        <UiButton variant="primary" :loading="submitting" :disabled="!form.user_id" @click="onAdd">
          添加
        </UiButton>
      </template>
    </UiDialog>
  </div>
</template>
