<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { toast } from '@/ui'
import { ArrowLeft, Building2, Eye, EyeOff, Globe, IdCard, Lock, Mail, User, Users } from 'lucide-vue-next'
import { useAuthStore } from '@/stores/auth'
import { UiButton } from '@/ui'
import { listOpenOrganizations, getInviteInfo, type OpenOrg } from '@/api/organizations'
import { useFormValidation } from '@/composables/useFormValidation'

const route = useRoute()
const router = useRouter()
const auth = useAuthStore()

// ── URL 邀请码 ──
const inviteCodeFromUrl = ref((route.query.invite_code as string) || '')
const invitedOrgName = ref('')
const loadingInviteInfo = ref(false)

// ── 步骤控制 ──
const step = ref<'choose' | 'form'>(inviteCodeFromUrl.value ? 'form' : 'choose')
const orgMode = ref<'create' | 'join' | 'personal'>(inviteCodeFromUrl.value ? 'join' : 'create')

// ── 表单 ──
const form = reactive({
  username: '',
  email: '',
  display_name: '',
  password: '',
  confirm_password: '',
  org_name: '',
  org_slug: '',
})

// ── 密码可见切换 ──
const showPassword = ref(false)
const showConfirmPassword = ref(false)

// ── 开放组织列表 ──
const openOrgs = ref<OpenOrg[]>([])
const selectedOrgId = ref<number | null>(null)
const loadingOrgs = ref(false)
const orgsError = ref('')

const submitting = ref(false)

// ── 表单验证 ──
const { errors, validateField, validateAll } = useFormValidation(form, {
  username(v) {
    const s = (v as string).trim()
    if (!s) return '请输入用户名'
    if (s.length < 3 || s.length > 32) return '长度 3-32 字符'
    return ''
  },
  email(v) {
    const s = (v as string).trim()
    if (!s) return '请输入邮箱'
    if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(s)) return '邮箱格式不正确'
    return ''
  },
  display_name(v) {
    if (!(v as string).trim()) return '请输入显示名'
    return ''
  },
  password(v) {
    const s = v as string
    if (!s) return '请输入密码'
    if (s.length < 6 || s.length > 64) return '密码长度 6-64'
    return ''
  },
  confirm_password(v) {
    const s = v as string
    if (!s) return '请确认密码'
    if (s !== form.password) return '两次密码不一致'
    return ''
  },
  org_name(v) {
    if (orgMode.value !== 'create') return ''
    if (!(v as string).trim()) return '请输入团队名称'
    return ''
  },
})

onMounted(async () => {
  // 携带邀请码：跳过模式选择，直接进入表单，查团队名
  if (inviteCodeFromUrl.value) {
    loadingInviteInfo.value = true
    try {
      const info = await getInviteInfo(inviteCodeFromUrl.value)
      if (info.valid) {
        invitedOrgName.value = info.org_name
      } else {
        toast.error(info.reason || '邀请码无效')
      }
    } catch {
      // 查不到也不阻塞注册，后端会再次校验
    } finally {
      loadingInviteInfo.value = false
    }
    return
  }

  // join 模式且无 URL 邀请码时，加载开放组织列表
  if (orgMode.value === 'join') {
    loadingOrgs.value = true
    try {
      openOrgs.value = await listOpenOrganizations()
    } catch {
      orgsError.value = '加载开放团队列表失败'
    } finally {
      loadingOrgs.value = false
    }
  }
})

function selectMode(mode: 'create' | 'join' | 'personal') {
  orgMode.value = mode
  step.value = 'form'
  // 切换到 join 模式时加载开放组织列表
  if (mode === 'join' && !inviteCodeFromUrl.value && openOrgs.value.length === 0) {
    loadingOrgs.value = true
    listOpenOrganizations()
      .then((list) => { openOrgs.value = list })
      .catch(() => { orgsError.value = '加载开放团队列表失败' })
      .finally(() => { loadingOrgs.value = false })
  }
}

function backToChoose() {
  step.value = 'choose'
}

function selectOrg(orgId: number) {
  selectedOrgId.value = orgId
}

const submitPayload = computed(() => {
  const base = {
    username: form.username,
    email: form.email,
    password: form.password,
    display_name: form.display_name,
    org_mode: orgMode.value,
  }
  if (orgMode.value === 'create') {
    return {
      ...base,
      org_name: form.org_name || undefined,
      org_slug: form.org_slug || undefined,
    }
  }
  if (orgMode.value === 'join') {
    // 优先使用 URL 中的 invite_code
    if (inviteCodeFromUrl.value) {
      return { ...base, invite_code: inviteCodeFromUrl.value }
    }
    // 否则使用选中的开放组织 ID
    return { ...base, org_id: selectedOrgId.value! }
  }
  // personal
  return base
})

async function onSubmit() {
  // 加入模式额外校验：开放组织列表模式下需选中一个
  if (orgMode.value === 'join' && !inviteCodeFromUrl.value && !selectedOrgId.value) {
    toast.error('请选择一个要加入的团队')
    return
  }
  if (!validateAll()) return
  submitting.value = true
  try {
    const user = await auth.register(submitPayload.value)
    toast.success(`注册成功，欢迎 ${user.display_name}`)
    await router.replace('/')
  } finally {
    submitting.value = false
  }
}
</script>

<template>
  <!-- ── 步骤 1：选择模式 ── -->
  <div v-if="step === 'choose'" class="flex flex-col gap-4">
    <h2 class="m-0 text-center text-[22px] font-bold text-[var(--color-text)]">创建账号</h2>
    <p class="m-0 mb-2 text-center text-[13px] text-[var(--color-text-muted)]">
      选择适合你的工作方式
    </p>

    <button
      class="flex flex-col items-center gap-3 p-5 rounded-xl border-2 border-[var(--color-border)]
             bg-[var(--color-surface)] hover:border-[var(--color-primary)] hover:bg-[var(--color-primary)]/5
             transition-colors cursor-pointer text-left w-full"
      @click="selectMode('personal')"
    >
      <div class="flex h-12 w-12 items-center justify-center rounded-full bg-[var(--color-primary)]/10">
        <User :size="24" class="text-[var(--color-primary)]" />
      </div>
      <div class="text-center">
        <div class="text-[16px] font-semibold text-[var(--color-text)]">个人使用</div>
        <div class="text-[13px] text-[var(--color-text-muted)] mt-0.5">
          创建个人工作空间，无需团队即可管理任务
        </div>
      </div>
    </button>

    <button
      class="flex flex-col items-center gap-3 p-5 rounded-xl border-2 border-[var(--color-border)]
             bg-[var(--color-surface)] hover:border-[var(--color-primary)] hover:bg-[var(--color-primary)]/5
             transition-colors cursor-pointer text-left w-full"
      @click="selectMode('create')"
    >
      <div class="flex h-12 w-12 items-center justify-center rounded-full bg-[var(--color-primary)]/10">
        <Building2 :size="24" class="text-[var(--color-primary)]" />
      </div>
      <div class="text-center">
        <div class="text-[16px] font-semibold text-[var(--color-text)]">创建新团队</div>
        <div class="text-[13px] text-[var(--color-text-muted)] mt-0.5">
          创建一个全新的工作空间，邀请队友加入
        </div>
      </div>
    </button>

    <button
      class="flex flex-col items-center gap-3 p-5 rounded-xl border-2 border-[var(--color-border)]
             bg-[var(--color-surface)] hover:border-[var(--color-primary)] hover:bg-[var(--color-primary)]/5
             transition-colors cursor-pointer text-left w-full"
      @click="selectMode('join')"
    >
      <div class="flex h-12 w-12 items-center justify-center rounded-full bg-[var(--color-primary)]/10">
        <Users :size="24" class="text-[var(--color-primary)]" />
      </div>
      <div class="text-center">
        <div class="text-[16px] font-semibold text-[var(--color-text)]">加入已有团队</div>
        <div class="text-[13px] text-[var(--color-text-muted)] mt-0.5">
          浏览并加入开放团队，或通过邀请链接加入
        </div>
      </div>
    </button>

    <div class="text-center text-[13px] text-[var(--color-text-muted)] mt-2">
      已有账号？
      <router-link to="/auth/login" class="font-semibold text-[var(--color-primary)] hover:underline">
        去登录
      </router-link>
    </div>
  </div>

  <!-- ── 步骤 2：填写注册表单 ── -->
  <form v-else class="flex flex-col" @submit.prevent="onSubmit">
    <!-- 返回按钮（邀请模式不显示） -->
    <button
      v-if="!inviteCodeFromUrl"
      type="button"
      class="flex items-center gap-1 text-[13px] text-[var(--color-text-muted)] hover:text-[var(--color-text)]
             transition-colors -mt-1 mb-3 cursor-pointer"
      @click="backToChoose"
    >
      <ArrowLeft :size="14" />
      返回选择
    </button>

    <!-- 邀请模式标题 -->
    <template v-if="inviteCodeFromUrl">
      <h2 class="m-0 mb-2 text-center text-[22px] font-bold text-[var(--color-text)]">创建账号</h2>
      <div class="flex items-center justify-center gap-2 mb-5 px-3 py-2 rounded-lg bg-[var(--color-primary)]/5 border border-[var(--color-primary)]/20">
        <Building2 :size="16" class="text-[var(--color-primary)] shrink-0" />
        <span class="text-[14px] text-[var(--color-text)]">
          被邀请加入
          <strong v-if="loadingInviteInfo" class="text-[var(--color-text-muted)]">…</strong>
          <strong v-else class="text-[var(--color-primary)]">{{ invitedOrgName || '团队' }}</strong>
        </span>
      </div>
    </template>

    <!-- 普通模式标题 -->
    <template v-else>
      <h2 class="m-0 mb-1 text-center text-[22px] font-bold text-[var(--color-text)]">
        {{ orgMode === 'create' ? '创建账号 & 团队' : orgMode === 'join' ? '加入团队' : '创建个人账号' }}
      </h2>
      <p class="m-0 mb-5 text-center text-[13px] text-[var(--color-text-muted)]">
        {{ orgMode === 'create' ? '创建您的账号并同时创建一个新团队' : orgMode === 'join' ? '创建账号并加入已有团队' : '创建您的个人工作空间' }}
      </p>
    </template>

    <div class="flex flex-col gap-3.5">
      <!-- 创建模式：团队信息 -->
      <div v-if="orgMode === 'create'" class="p-3 rounded-lg bg-[var(--color-primary)]/5 border border-dashed border-[var(--color-primary)]/30">
        <div class="text-xs font-semibold text-[var(--color-primary)] mb-2">团队信息</div>
        <div class="flex flex-col gap-3">
          <div>
            <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">团队名称 *</label>
            <div class="relative">
              <Building2 :size="16" class="absolute left-3 top-1/2 -translate-y-1/2 text-[var(--color-text-faint)]" />
              <input
                v-model="form.org_name"
                type="text"
                placeholder="你的团队叫什么？"
                class="w-full h-11 pl-9 pr-3 text-[15px] rounded-md bg-[var(--color-surface)] text-[var(--color-text)]
                       border outline-none transition-colors
                       placeholder:text-[var(--color-text-faint)]
                       focus:border-[var(--color-primary)] focus:ring-2 focus:ring-[var(--color-primary)]/20"
                :class="errors.org_name ? 'border-[var(--color-danger)]' : 'border-[var(--color-border)]'"
                @blur="validateField('org_name')"
                @input="errors.org_name = ''"
              />
            </div>
            <p v-if="errors.org_name" class="text-xs text-[var(--color-danger)] mt-1">{{ errors.org_name }}</p>
          </div>
          <div>
            <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">团队标识（可选）</label>
            <div class="relative">
              <span class="absolute left-3 top-1/2 -translate-y-1/2 text-[13px] text-[var(--color-text-faint)]">@</span>
              <input
                v-model="form.org_slug"
                type="text"
                placeholder="不填则自动生成"
                class="w-full h-11 pl-7 pr-3 text-[15px] rounded-md bg-[var(--color-surface)] text-[var(--color-text)]
                       border outline-none transition-colors
                       placeholder:text-[var(--color-text-faint)]
                       focus:border-[var(--color-primary)] focus:ring-2 focus:ring-[var(--color-primary)]/20
                       border-[var(--color-border)]"
              />
            </div>
          </div>
        </div>
      </div>

      <!-- 加入模式：邀请码自动 / 开放组织列表 -->
      <div v-if="orgMode === 'join'" class="p-3 rounded-lg bg-[var(--color-primary)]/5 border border-dashed border-[var(--color-primary)]/30">
        <div class="text-xs font-semibold text-[var(--color-primary)] mb-2">选择团队</div>

        <!-- 有 URL 邀请码：自动使用 -->
        <div v-if="inviteCodeFromUrl" class="space-y-2">
          <div class="flex items-center gap-2 text-[14px] text-[var(--color-text)]">
            <Globe :size="16" class="text-[var(--color-primary)] shrink-0" />
            <span v-if="loadingInviteInfo" class="text-[var(--color-text-muted)]">正在获取团队信息…</span>
            <span v-else>
              注册后将自动加入
              <strong class="text-[var(--color-primary)]">{{ invitedOrgName || '团队' }}</strong>
            </span>
          </div>
          <p v-if="!loadingInviteInfo && !invitedOrgName" class="text-[12px] text-[var(--color-text-muted)]">
            若邀请码无效，注册时会提示错误
          </p>
        </div>

        <!-- 无邀请码：展示开放组织列表 -->
        <div v-else>
          <div v-if="loadingOrgs" class="text-[13px] text-[var(--color-text-muted)] py-2">加载中…</div>
          <div v-else-if="orgsError" class="text-[13px] text-[var(--color-danger)]">{{ orgsError }}</div>
          <div v-else-if="openOrgs.length === 0" class="text-[13px] text-[var(--color-text-muted)] py-2">
            暂无可加入的开放团队，请联系管理员获取邀请链接
          </div>
          <div v-else class="flex flex-col gap-2 max-h-48 overflow-y-auto">
            <button
              v-for="org in openOrgs"
              :key="org.id"
              type="button"
              class="flex items-center gap-3 p-3 rounded-lg border text-left transition-colors cursor-pointer"
              :class="selectedOrgId === org.id
                ? 'border-[var(--color-primary)] bg-[var(--color-primary)]/10'
                : 'border-[var(--color-border)] bg-[var(--color-surface)] hover:border-[var(--color-primary)]/50'"
              @click="selectOrg(org.id)"
            >
              <div class="flex h-9 w-9 shrink-0 items-center justify-center rounded-full bg-[var(--color-primary)]/10">
                <Building2 :size="18" class="text-[var(--color-primary)]" />
              </div>
              <div class="min-w-0">
                <div class="text-[14px] font-semibold text-[var(--color-text)] truncate">{{ org.name }}</div>
                <div class="text-[12px] text-[var(--color-text-muted)] truncate">
                  {{ org.description || '暂无简介' }}<span v-if="org.member_count > 0"> · {{ org.member_count }} 名成员</span>
                </div>
              </div>
            </button>
          </div>
        </div>
      </div>

      <!-- 用户信息字段 -->
      <div
        v-for="field in [
          { key: 'username',     label: '用户名',  icon: User,   type: 'text',     placeholder: '3-32 字符',         autocomplete: 'username' },
          { key: 'email',        label: '邮箱',    icon: Mail,   type: 'email',    placeholder: 'you@example.com',   autocomplete: 'email' },
          { key: 'display_name', label: '显示名',  icon: IdCard, type: 'text',     placeholder: '队友看到的名字',     autocomplete: 'name' },
        ] as const"
        :key="field.key"
      >
        <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">{{ field.label }}</label>
        <div class="relative">
          <component :is="field.icon" :size="16" class="absolute left-3 top-1/2 -translate-y-1/2 text-[var(--color-text-faint)]" />
          <input
            v-model="form[field.key]"
            :type="field.type"
            :autocomplete="field.autocomplete"
            :placeholder="field.placeholder"
            class="w-full h-11 pl-9 pr-3 text-[15px] rounded-md bg-[var(--color-surface)] text-[var(--color-text)]
                   border outline-none transition-colors
                   placeholder:text-[var(--color-text-faint)]
                   focus:border-[var(--color-primary)] focus:ring-2 focus:ring-[var(--color-primary)]/20"
            :class="errors[field.key] ? 'border-[var(--color-danger)]' : 'border-[var(--color-border)]'"
            @blur="validateField(field.key)"
            @input="errors[field.key] = ''"
          />
        </div>
        <p v-if="errors[field.key]" class="text-xs text-[var(--color-danger)] mt-1">{{ errors[field.key] }}</p>
      </div>

      <!-- 密码（带显示/隐藏切换） -->
      <div>
        <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">密码</label>
        <div class="relative">
          <Lock :size="16" class="absolute left-3 top-1/2 -translate-y-1/2 text-[var(--color-text-faint)]" />
          <input
            v-model="form.password"
            :type="showPassword ? 'text' : 'password'"
            autocomplete="new-password"
            placeholder="6-64 字符"
            class="w-full h-11 pl-9 pr-11 text-[15px] rounded-md bg-[var(--color-surface)] text-[var(--color-text)]
                   border outline-none transition-colors
                   placeholder:text-[var(--color-text-faint)]
                   focus:border-[var(--color-primary)] focus:ring-2 focus:ring-[var(--color-primary)]/20"
            :class="errors.password ? 'border-[var(--color-danger)]' : 'border-[var(--color-border)]'"
            @blur="validateField('password')"
            @input="errors.password = ''"
          />
          <button
            type="button"
            class="absolute right-3 top-1/2 -translate-y-1/2 text-[var(--color-text-faint)] hover:text-[var(--color-text)] cursor-pointer"
            @click="showPassword = !showPassword"
          >
            <EyeOff v-if="showPassword" :size="16" />
            <Eye v-else :size="16" />
          </button>
        </div>
        <p v-if="errors.password" class="text-xs text-[var(--color-danger)] mt-1">{{ errors.password }}</p>
      </div>

      <!-- 确认密码 -->
      <div>
        <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">确认密码</label>
        <div class="relative">
          <Lock :size="16" class="absolute left-3 top-1/2 -translate-y-1/2 text-[var(--color-text-faint)]" />
          <input
            v-model="form.confirm_password"
            :type="showConfirmPassword ? 'text' : 'password'"
            autocomplete="new-password"
            placeholder="再次输入密码"
            class="w-full h-11 pl-9 pr-11 text-[15px] rounded-md bg-[var(--color-surface)] text-[var(--color-text)]
                   border outline-none transition-colors
                   placeholder:text-[var(--color-text-faint)]
                   focus:border-[var(--color-primary)] focus:ring-2 focus:ring-[var(--color-primary)]/20"
            :class="errors.confirm_password ? 'border-[var(--color-danger)]' : 'border-[var(--color-border)]'"
            @blur="validateField('confirm_password')"
            @input="errors.confirm_password = ''"
          />
          <button
            type="button"
            class="absolute right-3 top-1/2 -translate-y-1/2 text-[var(--color-text-faint)] hover:text-[var(--color-text)] cursor-pointer"
            @click="showConfirmPassword = !showConfirmPassword"
          >
            <EyeOff v-if="showConfirmPassword" :size="16" />
            <Eye v-else :size="16" />
          </button>
        </div>
        <p v-if="errors.confirm_password" class="text-xs text-[var(--color-danger)] mt-1">{{ errors.confirm_password }}</p>
      </div>

      <UiButton
        as="button"
        type="submit"
        variant="primary"
        size="lg"
        :loading="submitting"
        class="!h-11 w-full !text-[15px] !font-semibold tracking-widest"
      >
        注&nbsp;册
      </UiButton>
    </div>

    <div class="text-center text-[13px] text-[var(--color-text-muted)] mt-4">
      已有账号？
      <router-link to="/auth/login" class="font-semibold text-[var(--color-primary)] hover:underline">
        去登录
      </router-link>
    </div>
  </form>
</template>
