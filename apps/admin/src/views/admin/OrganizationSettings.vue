<script setup lang="ts">
// 组织管理页（org_admin）：基本信息 / 成员管理
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import {
  Building2,
  Copy,
  Shield,
  ShieldOff,
  UserX,
  Users,
  ArrowLeft,
} from 'lucide-vue-next'
import {
  UiButton,
  UiInput,
  UiTextarea,
  UiCard,
  UiBadge,
  UiTabs,
  UiRadioGroup,
  toast,
  confirmDialog,
} from '@/ui'
import { useAuthStore } from '@/stores/auth'
import {
  updateOrganization,
  createOrganization,
  listOrgMembers,
  removeOrgMember,
  updateOrgMemberRole,
  createOrgInvite,
  listOrgInvites,
  type OrgMember,
  type OrgInvite,
} from '@/api/organizations'

const route = useRoute()
const router = useRouter()
const auth = useAuthStore()

// ── 模式判断 ──
const isCreateMode = computed(() => route.query.action === 'create')
const currentOrg = computed(() => auth.currentOrg)
const orgId = computed(() => auth.currentOrgId)
const isOrgAdmin = computed(() => currentOrg.value?.org_role === 'org_admin')

// ── Tab ──
const infoTab = ref<'info' | 'members'>('info')
const TAB_ITEMS = [
  { value: 'info' as const, label: '基本信息' },
  { value: 'members' as const, label: '成员' },
]

// ── 基本信息 ──
const savingInfo = ref(false)
const orgName = ref('')
const orgDescription = ref('')
const joinPolicy = ref<'open' | 'invite'>('invite')

const JOIN_POLICY_OPTIONS = [
  { value: 'open' as const, label: '开放加入（任何人可加入）' },
  { value: 'invite' as const, label: '仅邀请（需邀请码加入）' },
]

function syncOrg() {
  if (currentOrg.value) {
    orgName.value = currentOrg.value.name
    orgDescription.value = currentOrg.value.description || ''
    joinPolicy.value = currentOrg.value.join_policy
  }
}
syncOrg()

async function saveInfo() {
  if (!orgId.value) return
  if (!orgName.value.trim()) {
    toast.error('组织名称不能为空')
    return
  }
  savingInfo.value = true
  try {
    await updateOrganization(orgId.value, {
      name: orgName.value.trim(),
      description: orgDescription.value.trim(),
      join_policy: joinPolicy.value,
    })
    toast.success('组织信息已更新')
    await auth.fetchOrganizations()
  } catch {
    toast.error('保存失败')
  } finally {
    savingInfo.value = false
  }
}

// ── 创建组织 ──
const creating = ref(false)
const createName = ref('')
const createPolicy = ref<'open' | 'invite'>('invite')

async function doCreate() {
  if (!createName.value.trim()) {
    toast.error('组织名称不能为空')
    return
  }
  creating.value = true
  try {
    const org = await createOrganization({
      name: createName.value.trim(),
      join_policy: createPolicy.value,
    })
    toast.success(`组织「${org.name}」已创建`)
    await auth.switchOrg(org.id)
    router.replace('/settings/organization')
  } catch {
    toast.error('创建失败')
  } finally {
    creating.value = false
  }
}

// ── 成员管理 ──
const members = ref<OrgMember[]>([])
const loadingMembers = ref(false)

async function loadMembers() {
  if (!orgId.value) return
  loadingMembers.value = true
  try {
    members.value = await listOrgMembers(orgId.value)
  } catch {
    members.value = []
  } finally {
    loadingMembers.value = false
  }
}

async function doRemoveMember(m: OrgMember) {
  if (!orgId.value) return
  if (m.user_id === auth.user?.id) {
    toast.error('不能移除自己')
    return
  }
  const ok = await confirmDialog({
    title: '移除成员',
    message: `确定将「${m.display_name || m.username}」移出组织？`,
  })
  if (!ok) return
  try {
    await removeOrgMember(orgId.value, m.user_id)
    toast.success('成员已移除')
    await loadMembers()
  } catch {
    toast.error('移除失败')
  }
}

async function doToggleRole(m: OrgMember) {
  if (!orgId.value) return
  if (m.user_id === auth.user?.id) {
    toast.error('不能修改自己的角色')
    return
  }
  const newRole = m.org_role === 'org_admin' ? 'member' : 'org_admin'
  const label = newRole === 'org_admin' ? '提升为管理员' : '降级为普通成员'
  const ok = await confirmDialog({
    title: '修改角色',
    message: `确定将「${m.display_name || m.username}」${label}？`,
  })
  if (!ok) return
  try {
    await updateOrgMemberRole(orgId.value, m.user_id, newRole)
    toast.success(label + '成功')
    await loadMembers()
  } catch {
    toast.error('操作失败')
  }
}

// ── 邀请码（仅"仅邀请"策略时自动生成） ──
const invites = ref<OrgInvite[]>([])
const loadingInvites = ref(false)

async function loadInvites() {
  if (!orgId.value) return
  loadingInvites.value = true
  try {
    invites.value = await listOrgInvites(orgId.value)
    // 没有邀请码则自动生成一个（永不过期、无限使用）
    if (invites.value.length === 0) {
      await createOrgInvite(orgId.value, {})
      invites.value = await listOrgInvites(orgId.value)
    }
  } catch {
    invites.value = []
  } finally {
    loadingInvites.value = false
  }
}

const inviteLink = computed(() => {
  if (invites.value.length === 0) return ''
  return `${location.origin}/accept-invite?code=${invites.value[0].code}`
})

async function copyInviteLink(inv: OrgInvite) {
  const link = `${location.origin}/accept-invite?code=${inv.code}`
  try {
    await navigator.clipboard.writeText(link)
    toast.success('邀请链接已复制到剪贴板')
  } catch {
    // 降级：非安全上下文（如通过 IP 访问）fallback 到 execCommand
    fallbackCopy(link)
  }
}

/** execCommand 降级复制方案（兼容非 localhost/HTTPS 环境） */
function fallbackCopy(text: string) {
  const ta = document.createElement('textarea')
  ta.value = text
  ta.style.position = 'fixed'
  ta.style.left = '-9999px'
  ta.style.top = '-9999px'
  document.body.appendChild(ta)
  ta.focus()
  ta.select()
  try {
    const ok = document.execCommand('copy')
    if (ok) {
      toast.success('邀请链接已复制到剪贴板')
    } else {
      toast.error('复制失败，请手动复制')
    }
  } catch {
    toast.error('复制失败，请手动复制')
  } finally {
    document.body.removeChild(ta)
  }
}

function fmtTime(s: string): string {
  return new Date(s).toLocaleString('zh-CN', { hour12: false })
}

// ── 生命周期 ──
onMounted(() => {
  if (!isCreateMode.value && orgId.value) {
    loadMembers()
    loadInvites()
  }
})
</script>

<template>
  <div class="max-w-4xl mx-auto space-y-6">
    <!-- ============ 创建模式 ============ -->
    <template v-if="isCreateMode">
      <div class="flex items-center gap-3 mb-2">
        <button
          type="button"
          class="flex items-center gap-1 text-sm text-[var(--color-text-muted)] hover:text-[var(--color-text)] transition-colors cursor-pointer"
          @click="router.push('/settings/organization')"
        >
          <ArrowLeft :size="16" />
          返回
        </button>
      </div>

      <UiCard>
        <template #header>
          <div class="flex items-center gap-2">
            <Building2 :size="18" class="text-[var(--color-primary)]" />
            <span class="font-semibold">创建新组织</span>
          </div>
        </template>

        <div class="space-y-5">
          <div>
            <label class="block text-sm font-medium text-[var(--color-text)] mb-1.5">
              组织名称 <span class="text-red-500">*</span>
            </label>
            <UiInput
              v-model="createName"
              placeholder="输入组织名称"
              :maxlength="100"
              @keydown.enter="doCreate"
            />
          </div>

          <div>
            <label class="block text-sm font-medium text-[var(--color-text)] mb-2">
              加入策略
            </label>
            <UiRadioGroup
              v-model="createPolicy"
              :items="JOIN_POLICY_OPTIONS"
            />
          </div>

          <div class="flex items-center gap-3 pt-2">
            <UiButton
              :loading="creating"
              @click="doCreate"
            >
              创建组织
            </UiButton>
            <UiButton variant="secondary" @click="router.push('/settings/organization')">
              取消
            </UiButton>
          </div>
        </div>
      </UiCard>
    </template>

    <!-- ============ 无权限（非 org_admin 且非创建模式） ============ -->
    <template v-else-if="!isOrgAdmin">
      <UiCard>
        <template #header>
          <div class="flex items-center gap-2">
            <Building2 :size="18" class="text-[var(--color-text-muted)]" />
            <span class="font-semibold">组织管理</span>
          </div>
        </template>
        <div class="py-8 text-center">
          <p class="text-[var(--color-text-muted)]">
            你当前不是组织管理员，无法管理组织设置。
          </p>
          <p class="text-[var(--color-text-faint)] text-sm mt-1">
            请联系组织管理员进行设置变更。
          </p>
        </div>
      </UiCard>
    </template>

    <!-- ============ 正常管理模式 ============ -->
    <template v-else>
      <div class="flex items-center gap-2 mb-2">
        <Building2 :size="18" class="text-[var(--color-primary)]" />
        <h2 class="text-lg font-bold text-[var(--color-text)]">组织管理</h2>
      </div>

      <UiTabs v-model="infoTab" :items="TAB_ITEMS" class="mb-6" />

      <!-- ───── 基本信息 ───── -->
      <template v-if="infoTab === 'info'">
        <UiCard>
          <template #header>
            <span class="font-semibold">基本信息</span>
          </template>

          <div class="space-y-5">
            <div>
              <label class="block text-sm font-medium text-[var(--color-text)] mb-1.5">
                组织名称
              </label>
              <UiInput
                v-model="orgName"
                placeholder="组织名称"
                :maxlength="100"
              />
            </div>

            <div>
              <label class="block text-sm font-medium text-[var(--color-text)] mb-1.5">
                简介
              </label>
              <UiTextarea
                v-model="orgDescription"
                placeholder="一句话介绍你的团队…"
                :maxlength="500"
                :rows="3"
              />
            </div>

            <div>
              <label class="block text-sm font-medium text-[var(--color-text)] mb-2">
                加入策略
              </label>
              <UiRadioGroup
                v-model="joinPolicy"
                :items="JOIN_POLICY_OPTIONS"
              />
            </div>

            <!-- 仅邀请时才显示邀请链接 -->
            <template v-if="joinPolicy === 'invite'">
              <div class="border-t border-[var(--color-border)] pt-5">
                <div class="flex items-center gap-2 mb-3">
                  <span class="font-semibold text-sm text-[var(--color-text)]">邀请链接</span>
                  <span class="text-[11px] text-[var(--color-text-faint)]">（复制链接发给团队成员，打开即可加入）</span>
                </div>

                <div v-if="loadingInvites" class="py-6 text-center text-[var(--color-text-muted)] text-sm">
                  加载中...
                </div>

                <div
                  v-else-if="invites.length > 0"
                  class="flex items-center gap-2"
                >
                  <code class="flex-1 text-[13px] bg-[var(--color-surface-soft)] px-3 py-2 rounded font-mono break-all select-all">
                    {{ inviteLink }}
                  </code>
                  <UiButton
                    size="sm"
                    @click="copyInviteLink(invites[0])"
                  >
                    <Copy :size="14" />
                    复制
                  </UiButton>
                </div>
              </div>
            </template>

            <div class="flex items-center gap-3 pt-2 border-t border-[var(--color-border)]">
              <UiButton
                variant="primary"
                :loading="savingInfo"
                class="cursor-pointer"
                @click="saveInfo"
              >
                保存修改
              </UiButton>
            </div>
          </div>
        </UiCard>
      </template>

      <!-- ───── 成员 ───── -->
      <template v-if="infoTab === 'members'">
        <UiCard>
          <template #header>
            <div class="flex items-center gap-2">
              <Users :size="16" />
              <span class="font-semibold">组织成员</span>
              <UiBadge variant="ghost">{{ members.length }}</UiBadge>
            </div>
          </template>

          <div v-if="loadingMembers" class="py-6 text-center text-[var(--color-text-muted)] text-sm">
            加载中...
          </div>

          <table v-else class="w-full text-sm">
            <thead>
              <tr class="border-b border-[var(--color-border)]">
                <th class="text-left py-2 px-2 font-medium text-[var(--color-text-muted)]">成员</th>
                <th class="text-left py-2 px-2 font-medium text-[var(--color-text-muted)]">邮箱</th>
                <th class="text-left py-2 px-2 font-medium text-[var(--color-text-muted)]">角色</th>
                <th class="text-left py-2 px-2 font-medium text-[var(--color-text-muted)]">加入时间</th>
                <th class="text-right py-2 px-2 font-medium text-[var(--color-text-muted)]">操作</th>
              </tr>
            </thead>
            <tbody>
              <tr
                v-for="m in members"
                :key="m.user_id"
                class="border-b border-[var(--color-border)] hover:bg-[var(--color-surface-soft)] transition-colors"
              >
                <td class="py-2.5 px-2">
                  <div class="flex items-center gap-2">
                    <div
                      class="w-7 h-7 rounded-full flex items-center justify-center text-xs font-bold text-white shrink-0"
                      :style="{ background: `hsl(${(m.user_id * 47) % 360}, 55%, 52%)` }"
                    >
                      {{ (m.display_name || m.username).charAt(0).toUpperCase() }}
                    </div>
                    <div>
                      <div class="font-medium text-[var(--color-text)]">
                        {{ m.display_name || m.username }}
                      </div>
                      <div v-if="m.display_name" class="text-[11px] text-[var(--color-text-faint)]">
                        @{{ m.username }}
                      </div>
                    </div>
                  </div>
                </td>
                <td class="py-2.5 px-2 text-[var(--color-text-muted)]">{{ m.email }}</td>
                <td class="py-2.5 px-2">
                  <UiBadge :variant="m.org_role === 'org_admin' ? 'primary' : 'ghost'">
                    {{ m.org_role === 'org_admin' ? '管理员' : '成员' }}
                  </UiBadge>
                </td>
                <td class="py-2.5 px-2 text-[var(--color-text-muted)]">
                  {{ fmtTime(m.joined_at) }}
                </td>
                <td class="py-2.5 px-2 text-right">
                  <div v-if="m.user_id !== auth.user?.id" class="flex items-center justify-end gap-1">
                    <button
                      type="button"
                      class="inline-flex items-center gap-1 px-2 py-1 rounded-md text-xs cursor-pointer transition-colors
                             text-[var(--color-text-muted)] hover:text-[var(--color-primary)] hover:bg-[var(--color-primary-soft)]"
                      :title="m.org_role === 'org_admin' ? '降级为普通成员' : '提升为管理员'"
                      @click="doToggleRole(m)"
                    >
                      <ShieldOff v-if="m.org_role === 'org_admin'" :size="13" />
                      <Shield v-else :size="13" />
                      {{ m.org_role === 'org_admin' ? '降级' : '提管' }}
                    </button>
                    <button
                      type="button"
                      class="inline-flex items-center gap-1 px-2 py-1 rounded-md text-xs cursor-pointer transition-colors
                             text-[var(--color-text-muted)] hover:text-[var(--color-danger)] hover:bg-red-50 dark:hover:bg-red-950"
                      @click="doRemoveMember(m)"
                    >
                      <UserX :size="13" />
                      移除
                    </button>
                  </div>
                </td>
              </tr>
            </tbody>
          </table>
        </UiCard>
      </template>
    </template>
  </div>
</template>
