<script setup lang="ts">
import { reactive, ref } from 'vue'
import { useRouter } from 'vue-router'
import { toast } from '@/ui'
import { IdCard, Lock, Mail, User } from 'lucide-vue-next'
import { useAuthStore } from '@/stores/auth'
import { UiButton } from '@/ui'

const router = useRouter()
const auth = useAuthStore()

const form = reactive({
  username: '',
  email: '',
  display_name: '',
  password: '',
})

const errors = reactive({ username: '', email: '', display_name: '', password: '' })
const submitting = ref(false)

function validate(): boolean {
  errors.username = ''
  errors.email = ''
  errors.display_name = ''
  errors.password = ''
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
  return ok
}

async function onSubmit() {
  if (!validate()) return
  submitting.value = true
  try {
    const user = await auth.register({
      username: form.username,
      email: form.email,
      display_name: form.display_name,
      password: form.password,
    })
    toast.success(`注册成功，欢迎 ${user.display_name}`)
    await router.replace('/')
  } finally {
    submitting.value = false
  }
}
</script>

<template>
  <form class="flex flex-col" @submit.prevent="onSubmit">
    <h2 class="m-0 mb-1 text-center text-[22px] font-bold text-[var(--color-text)]">创建账号</h2>
    <p class="m-0 mb-5 text-center text-[13px] text-[var(--color-text-muted)]">
      首位注册账号自动获得系统管理员权限 👑
    </p>

    <div class="flex flex-col gap-3.5">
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
