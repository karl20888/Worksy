<script setup lang="ts">
import { computed, reactive, ref } from 'vue'
import { useRouter } from 'vue-router'
import { toast } from '@/ui'
import { ArrowLeft, Building2, IdCard, Lock, Mail, User, UserPlus } from 'lucide-vue-next'
import { useAuthStore } from '@/stores/auth'
import { UiButton } from '@/ui'

const router = useRouter()
const auth = useAuthStore()

// ── 步骤控制 ──
const step = ref<'choose' | 'form'>('choose')
const orgMode = ref<'create' | 'join'>('create')

// ── 表单 ──
const form = reactive({
  username: '',
  email: '',
  display_name: '',
  password: '',
  org_name: '',
  org_slug: '',
  invite_code: '',
})

const errors = reactive({
  username: '',
  email: '',
  display_name: '',
  password: '',
  org_name: '',
  invite_code: '',
})
const submitting = ref(false)

function selectMode(mode: 'create' | 'join') {
  orgMode.value = mode
  step.value = 'form'
}

function backToChoose() {
  step.value = 'choose'
}

function validate(): boolean {
  errors.username = ''
  errors.email = ''
  errors.display_name = ''
  errors.password = ''
  errors.org_name = ''
  errors.invite_code = ''
  let ok = true

  if (!form.username.trim()) {
    errors.username = '请输入用户名'
    ok = false
  } else if (form.username.length < 3 || form.username.length > 32) {
    errors.username = '长度 3-32 字符'
    ok = false
  }
  if (!form.email.trim()) {
    errors.email = '请输入邮箱'
    ok = false
  } else if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(form.email)) {
    errors.email = '邮箱格式不正确'
    ok = false
  }
  if (!form.display_name.trim()) {
    errors.display_name = '请输入显示名'
    ok = false
  }
  if (!form.password) {
    errors.password = '请输入密码'
    ok = false
  } else if (form.password.length < 6 || form.password.length > 64) {
    errors.password = '密码长度 6-64'
    ok = false
  }
  if (orgMode.value === 'create' && !form.org_name.trim()) {
    errors.org_name = '请输入团队名称'
    ok = false
  }
  if (orgMode.value === 'join' && !form.invite_code.trim()) {
    errors.invite_code = '请输入邀请码'
    ok = false
  }
  return ok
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
  return {
    ...base,
    invite_code: form.invite_code || undefined,
  }
})

async function onSubmit() {
  if (!validate()) return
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
  <!-- ── 步骤 1：选择团队模式 ── -->
  <div v-if="step === 'choose'" class="flex flex-col gap-4">
    <h2 class="m-0 text-center text-[22px] font-bold text-[var(--color-text)]">创建账号</h2>
    <p class="m-0 mb-2 text-center text-[13px] text-[var(--color-text-muted)]">
      首位注册账号自动获得系统管理员权限
    </p>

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
        <UserPlus :size="24" class="text-[var(--color-primary)]" />
      </div>
      <div class="text-center">
        <div class="text-[16px] font-semibold text-[var(--color-text)]">加入已有团队</div>
        <div class="text-[13px] text-[var(--color-text-muted)] mt-0.5">
          使用邀请码加入队友已创建的工作空间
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
    <!-- 返回按钮 -->
    <button
      type="button"
      class="flex items-center gap-1 text-[13px] text-[var(--color-text-muted)] hover:text-[var(--color-text)]
             transition-colors -mt-1 mb-3 cursor-pointer"
      @click="backToChoose"
    >
      <ArrowLeft :size="14" />
      返回选择
    </button>

    <h2 class="m-0 mb-1 text-center text-[22px] font-bold text-[var(--color-text)]">
      {{ orgMode === 'create' ? '创建账号 & 团队' : '加入团队' }}
    </h2>
    <p class="m-0 mb-5 text-center text-[13px] text-[var(--color-text-muted)]">
      {{ orgMode === 'create' ? '创建您的账号并同时创建一个新团队' : '创建您的账号并凭邀请码加入团队' }}
    </p>

    <div class="flex flex-col gap-3.5">
      <!-- 组织相关字段（根据模式） -->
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

      <div v-if="orgMode === 'join'" class="p-3 rounded-lg bg-[var(--color-primary)]/5 border border-dashed border-[var(--color-primary)]/30">
        <div class="text-xs font-semibold text-[var(--color-primary)] mb-2">邀请信息</div>
        <div>
          <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">邀请码 *</label>
          <div class="relative">
            <UserPlus :size="16" class="absolute left-3 top-1/2 -translate-y-1/2 text-[var(--color-text-faint)]" />
            <input
              v-model="form.invite_code"
              type="text"
              placeholder="粘贴团队邀请码"
              class="w-full h-11 pl-9 pr-3 text-[15px] rounded-md bg-[var(--color-surface)] text-[var(--color-text)]
                     border outline-none transition-colors
                     placeholder:text-[var(--color-text-faint)]
                     focus:border-[var(--color-primary)] focus:ring-2 focus:ring-[var(--color-primary)]/20"
              :class="errors.invite_code ? 'border-[var(--color-danger)]' : 'border-[var(--color-border)]'"
            />
          </div>
          <p v-if="errors.invite_code" class="text-xs text-[var(--color-danger)] mt-1">{{ errors.invite_code }}</p>
        </div>
      </div>

      <!-- 用户信息字段 -->
      <div
        v-for="field in [
          { key: 'username',     label: '用户名',  icon: User,   type: 'text',     placeholder: '3-32 字符',         autocomplete: 'username' },
          { key: 'email',        label: '邮箱',    icon: Mail,   type: 'email',    placeholder: 'you@example.com',   autocomplete: 'email' },
          { key: 'display_name', label: '显示名',  icon: IdCard, type: 'text',     placeholder: '队友看到的名字',     autocomplete: 'name' },
          { key: 'password',     label: '密码',    icon: Lock,   type: 'password', placeholder: '6-64 字符',         autocomplete: 'new-password' },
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
          />
        </div>
        <p v-if="errors[field.key]" class="text-xs text-[var(--color-danger)] mt-1">{{ errors[field.key] }}</p>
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
