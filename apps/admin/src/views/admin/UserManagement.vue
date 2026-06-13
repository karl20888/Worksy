<script setup lang="ts">
// 用户管理（super_admin）：搜索/状态筛选/分页 + 新建用户 + 禁用调角重置密码。
import { computed, onMounted, ref } from 'vue'
import { Users, Plus, Search } from 'lucide-vue-next'
import {
  UiButton, UiInput, UiCard, UiBadge, UiSelect, UiDialog, UiAvatar,
  toast, confirmDialog, promptDialog, type SelectOption,
} from '@/ui'
import {
  listUsers, createUser, updateUser,
  type AdminUser, type CreateUserPayload,
} from '@/api/adminUsers'
import { useAuthStore } from '@/stores/auth'

const auth = useAuthStore()

const items = ref<AdminUser[]>([])
const total = ref(0)
const page = ref(1)
const perPage = 20
const loading = ref(false)
const q = ref('')
const activeFilter = ref<'all' | 'active' | 'disabled'>('all')

const FILTER_OPTIONS: SelectOption[] = [
  { label: '全部状态', value: 'all' },
  { label: '仅启用', value: 'active' },
  { label: '仅禁用', value: 'disabled' },
]

const ROLE_OPTIONS: SelectOption[] = [
  { label: '成员', value: 'member' },
  { label: '超级管理员', value: 'super_admin' },
]

const totalPages = computed(() => Math.max(1, Math.ceil(total.value / perPage)))

async function load() {
  loading.value = true
  try {
    const resp = await listUsers({
      page: page.value,
      per_page: perPage,
      q: q.value.trim() || undefined,
      is_active:
        activeFilter.value === 'all' ? undefined : activeFilter.value === 'active',
    })
    items.value = resp.items
    total.value = resp.total
  } finally {
    loading.value = false
  }
}

function search() {
  page.value = 1
  load()
}

function goPage(p: number) {
  page.value = Math.min(Math.max(1, p), totalPages.value)
  load()
}

function fmtTime(s: string | null): string {
  if (!s) return '从未登录'
  return new Date(s).toLocaleString('zh-CN', { hour12: false })
}

function isSelf(u: AdminUser): boolean {
  return u.id === auth.user?.id
}

// ---- 行操作 ----
async function toggleActive(u: AdminUser) {
  const action = u.is_active ? '禁用' : '启用'
  const ok = await confirmDialog({
    title: `${action}账号`,
    message: u.is_active
      ? `确定禁用「${u.display_name}」？该账号将立即无法登录（已发的内容保留）。`
      : `确定恢复「${u.display_name}」的登录权限？`,
    confirmText: action,
  })
  if (!ok) return
  await updateUser(u.id, { is_active: !u.is_active })
  toast.success(`已${action}`)
  await load()
}

async function toggleRole(u: AdminUser) {
  const promoting = u.system_role === 'member'
  const ok = await confirmDialog({
    title: promoting ? '设为超级管理员' : '降为成员',
    message: promoting
      ? `「${u.display_name}」将获得全部系统权限（用户管理/系统配置等），确定？`
      : `「${u.display_name}」将失去系统管理权限，确定？`,
    confirmText: '确定',
  })
  if (!ok) return
  await updateUser(u.id, { system_role: promoting ? 'super_admin' : 'member' })
  toast.success('角色已更新')
  await load()
}

async function resetPassword(u: AdminUser) {
  const pw = await promptDialog({
    title: `重置「${u.display_name}」的密码`,
    message: '输入新密码（6~64 位），重置后请线下告知本人并提醒尽快修改。',
    placeholder: '新密码',
    inputType: 'password',
  })
  if (pw === null) return
  if (pw.length < 6 || pw.length > 64) {
    toast.warning('密码长度须为 6~64 位')
    return
  }
  await updateUser(u.id, { new_password: pw })
  toast.success('密码已重置')
}

// ---- 新建用户 ----
const dialogOpen = ref(false)
const submitting = ref(false)
const form = ref<CreateUserPayload>({
  username: '',
  email: '',
  password: '',
  display_name: '',
  system_role: 'member',
})

function openCreate() {
  form.value = { username: '', email: '', password: '', display_name: '', system_role: 'member' }
  dialogOpen.value = true
}

async function onSubmit() {
  const f = form.value
  if (f.username.trim().length < 3) {
    toast.warning('用户名至少 3 个字符')
    return
  }
  if (!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(f.email.trim())) {
    toast.warning('邮箱格式不正确')
    return
  }
  if (f.password.length < 6) {
    toast.warning('初始密码至少 6 位')
    return
  }
  if (!f.display_name.trim()) {
    toast.warning('请填写显示名')
    return
  }
  submitting.value = true
  try {
    await createUser({
      ...f,
      username: f.username.trim(),
      email: f.email.trim(),
      display_name: f.display_name.trim(),
    })
    dialogOpen.value = false
    toast.success('用户已创建，请线下告知初始密码')
    await load()
  } finally {
    submitting.value = false
  }
}

onMounted(load)
</script>

<template>
  <div class="mx-auto max-w-4xl p-6 space-y-6">
    <header class="flex items-center justify-between">
      <div class="flex items-center gap-2">
        <Users :size="20" class="text-[var(--color-primary)]" />
        <div>
          <h1 class="text-lg font-semibold text-[var(--color-text)]">用户管理</h1>
          <p class="text-xs text-[var(--color-text-faint)]">
            账号启停 · 角色调整 · 密码重置；关闭注册后由这里拉人
          </p>
        </div>
      </div>
      <UiButton variant="primary" @click="openCreate"><Plus :size="14" /> 新建用户</UiButton>
    </header>

    <!-- 工具栏 -->
    <div class="flex items-center gap-2">
      <div class="w-64">
        <UiInput
          v-model="q"
          placeholder="搜索用户名 / 显示名 / 邮箱"
          @keydown.enter="search"
        />
      </div>
      <div class="w-32">
        <UiSelect v-model="activeFilter" :options="FILTER_OPTIONS" @update:model-value="search" />
      </div>
      <UiButton size="sm" variant="outline" @click="search"><Search :size="14" /> 查询</UiButton>
      <span class="ml-auto text-xs text-[var(--color-text-faint)]">共 {{ total }} 人</span>
    </div>

    <!-- 列表 -->
    <div class="space-y-2">
      <div v-if="loading" class="text-sm text-[var(--color-text-faint)]">加载中…</div>
      <div v-else-if="items.length === 0" class="text-sm text-[var(--color-text-faint)]">
        没有匹配的用户。
      </div>
      <UiCard v-for="u in items" :key="u.id">
        <div class="flex items-center justify-between p-3.5 gap-3">
          <div class="flex items-center gap-3 min-w-0">
            <UiAvatar :name="u.display_name" :src="u.avatar_url" :size="36" />
            <div class="min-w-0">
              <div class="flex items-center gap-2">
                <span class="font-medium text-[var(--color-text)]">{{ u.display_name }}</span>
                <span class="text-xs text-[var(--color-text-faint)] font-mono">@{{ u.username }}</span>
                <UiBadge v-if="u.system_role === 'super_admin'" class="!text-amber-600">超管</UiBadge>
                <UiBadge v-if="!u.is_active" class="!text-[var(--color-text-faint)]">已禁用</UiBadge>
                <UiBadge v-if="isSelf(u)" class="!text-[var(--color-primary)]">我</UiBadge>
              </div>
              <div class="flex items-center gap-3 text-xs text-[var(--color-text-faint)]">
                <span class="truncate">{{ u.email }}</span>
                <span class="shrink-0">最后登录：{{ fmtTime(u.last_login_at) }}</span>
              </div>
            </div>
          </div>
          <div class="flex items-center gap-2 shrink-0">
            <UiButton size="sm" variant="outline" @click="resetPassword(u)">重置密码</UiButton>
            <UiButton size="sm" variant="outline" :disabled="isSelf(u)" @click="toggleRole(u)">
              {{ u.system_role === 'member' ? '设为超管' : '降为成员' }}
            </UiButton>
            <UiButton
              size="sm"
              :variant="u.is_active ? 'danger' : 'primary'"
              :disabled="isSelf(u)"
              @click="toggleActive(u)"
            >
              {{ u.is_active ? '禁用' : '启用' }}
            </UiButton>
          </div>
        </div>
      </UiCard>
    </div>

    <!-- 分页 -->
    <div v-if="totalPages > 1" class="flex items-center justify-center gap-3 text-sm">
      <UiButton size="sm" variant="outline" :disabled="page <= 1" @click="goPage(page - 1)">
        上一页
      </UiButton>
      <span class="text-[var(--color-text-faint)]">第 {{ page }} / {{ totalPages }} 页</span>
      <UiButton size="sm" variant="outline" :disabled="page >= totalPages" @click="goPage(page + 1)">
        下一页
      </UiButton>
    </div>

    <!-- 新建用户 -->
    <UiDialog v-model:open="dialogOpen" title="新建用户">
      <div class="space-y-3">
        <div class="grid grid-cols-2 gap-3">
          <div>
            <label class="block text-xs text-[var(--color-text-faint)] mb-1">用户名（登录用）</label>
            <UiInput v-model="form.username" placeholder="3~32 字符" />
          </div>
          <div>
            <label class="block text-xs text-[var(--color-text-faint)] mb-1">显示名</label>
            <UiInput v-model="form.display_name" placeholder="团队里显示的名字" />
          </div>
        </div>
        <div>
          <label class="block text-xs text-[var(--color-text-faint)] mb-1">邮箱</label>
          <UiInput v-model="form.email" type="email" placeholder="you@example.com" />
        </div>
        <div class="grid grid-cols-2 gap-3">
          <div>
            <label class="block text-xs text-[var(--color-text-faint)] mb-1">初始密码</label>
            <UiInput v-model="form.password" type="password" placeholder="6~64 位，线下告知" />
          </div>
          <div>
            <label class="block text-xs text-[var(--color-text-faint)] mb-1">系统角色</label>
            <UiSelect v-model="form.system_role" :options="ROLE_OPTIONS" />
          </div>
        </div>
        <div class="flex justify-end gap-2 pt-2">
          <UiButton variant="secondary" @click="dialogOpen = false">取消</UiButton>
          <UiButton variant="primary" :loading="submitting" @click="onSubmit">创建</UiButton>
        </div>
      </div>
    </UiDialog>
  </div>
</template>
