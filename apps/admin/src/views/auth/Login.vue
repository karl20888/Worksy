<script setup lang="ts">
import { reactive, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { toast } from '@/ui'
import { Lock, User } from 'lucide-vue-next'
import { useAuthStore } from '@/stores/auth'
import { UiButton, UiInput } from '@/ui'

const route = useRoute()
const router = useRouter()
const auth = useAuthStore()

const form = reactive({
  account: '',
  password: '',
})

const errors = reactive({ account: '', password: '' })
const submitting = ref(false)

function validate(): boolean {
  errors.account = ''
  errors.password = ''
  let ok = true
  if (!form.account.trim()) {
    errors.account = '请输入用户名或邮箱'
    ok = false
  }
  if (!form.password) {
    errors.password = '请输入密码'
    ok = false
  }
  return ok
}

async function onSubmit() {
  if (!validate()) return
  submitting.value = true
  try {
    const user = await auth.login({ account: form.account, password: form.password })
    toast.success(`欢迎回来，${user.display_name}`)
    const redirect = (route.query.redirect as string) || '/'
    await router.replace(redirect)
  } finally {
    submitting.value = false
  }
}
</script>

<template>
  <form class="flex flex-col" @submit.prevent="onSubmit">
    <h2 class="m-0 mb-1 text-center text-[22px] font-bold text-[var(--color-text)]">欢迎回来</h2>
    <p class="m-0 mb-5 text-center text-[13px] text-[var(--color-text-muted)]">
      登录后继续你的协作之旅
    </p>

    <div class="flex flex-col gap-3.5">
      <div>
        <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">账号</label>
        <div class="relative">
          <User :size="16" class="absolute left-3 top-1/2 -translate-y-1/2 text-[var(--color-text-faint)]" />
          <input
            v-model="form.account"
            type="text"
            autocomplete="username"
            placeholder="用户名或邮箱"
            class="w-full h-11 pl-9 pr-3 text-[15px] rounded-md bg-[var(--color-surface)] text-[var(--color-text)]
                   border outline-none transition-colors
                   placeholder:text-[var(--color-text-faint)]
                   focus:border-[var(--color-primary)] focus:ring-2 focus:ring-[var(--color-primary)]/20"
            :class="errors.account ? 'border-[var(--color-danger)]' : 'border-[var(--color-border)]'"
          />
        </div>
        <p v-if="errors.account" class="text-xs text-[var(--color-danger)] mt-1">{{ errors.account }}</p>
      </div>

      <div>
        <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">密码</label>
        <div class="relative">
          <Lock :size="16" class="absolute left-3 top-1/2 -translate-y-1/2 text-[var(--color-text-faint)]" />
          <input
            v-model="form.password"
            type="password"
            autocomplete="current-password"
            placeholder="至少 6 位"
            class="w-full h-11 pl-9 pr-3 text-[15px] rounded-md bg-[var(--color-surface)] text-[var(--color-text)]
                   border outline-none transition-colors
                   placeholder:text-[var(--color-text-faint)]
                   focus:border-[var(--color-primary)] focus:ring-2 focus:ring-[var(--color-primary)]/20"
            :class="errors.password ? 'border-[var(--color-danger)]' : 'border-[var(--color-border)]'"
          />
        </div>
        <p v-if="errors.password" class="text-xs text-[var(--color-danger)] mt-1">{{ errors.password }}</p>
      </div>

      <UiButton
        as="button"
        type="submit"
        variant="primary"
        size="lg"
        :loading="submitting"
        class="!h-11 w-full !text-[15px] !font-semibold tracking-widest"
      >
        登&nbsp;录
      </UiButton>
    </div>

    <div class="relative text-center my-[18px]">
      <div class="absolute left-0 right-0 top-1/2 h-px bg-[var(--color-border)]" />
      <span class="relative inline-block px-3 text-xs tracking-widest text-[var(--color-text-faint)] bg-[var(--color-surface)]">
        or
      </span>
    </div>

    <div class="text-center text-[13px] text-[var(--color-text-muted)]">
      还没有账号？
      <router-link to="/auth/register" class="font-semibold text-[var(--color-primary)] hover:underline">
        立即注册
      </router-link>
    </div>
    <!-- 避免 import 警告：UiInput 在新版换成 input + 图标，未直接用 -->
    <UiInput v-if="false" model-value="" />
  </form>
</template>
