<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { Building2 } from 'lucide-vue-next'
import { UiButton, UiCard, toast } from '@/ui'
import { useAuthStore } from '@/stores/auth'
import { joinOrganization } from '@/api/organizations'

const route = useRoute()
const router = useRouter()
const auth = useAuthStore()

const code = (route.query.code as string) || ''
const loading = ref(false)
const error = ref('')

async function doJoin() {
  if (!auth.isAuthenticated) {
    // 未登录 → 跳转登录页，登录后回到这里
    router.replace({ name: 'login', query: { redirect: `/accept-invite?code=${code}` } })
    return
  }

  loading.value = true
  error.value = ''
  try {
    const org = await joinOrganization(code)
    toast.success(`已加入「${org.name}」`)
    await auth.switchOrg(org.id)
    router.replace({ name: 'workspace' })
  } catch (e: unknown) {
    const err = e as { response?: { data?: { message?: string } }; message?: string }
    const detail = err?.response?.data?.message ?? err?.message ?? '未知错误'
    error.value = typeof detail === 'string' ? detail : '加入失败，邀请码可能已失效'
  } finally {
    loading.value = false
  }
}

onMounted(() => {
  if (!code) {
    error.value = '缺少邀请码'
    return
  }
  doJoin()
})
</script>

<template>
  <div class="min-h-screen flex items-center justify-center bg-[var(--color-surface)]">
    <UiCard class="w-full max-w-md">
      <template #header>
        <div class="flex items-center gap-2">
          <Building2 :size="18" class="text-[var(--color-primary)]" />
          <span class="font-semibold">加入团队</span>
        </div>
      </template>

      <div class="py-6 text-center space-y-4">
        <div v-if="loading" class="text-[var(--color-text-muted)]">
          <p>正在处理邀请…</p>
        </div>

        <div v-else-if="error" class="space-y-4">
          <p class="text-[var(--color-danger)]">{{ error }}</p>
          <UiButton variant="secondary" @click="router.push({ name: 'workspace' })">
            返回工作台
          </UiButton>
        </div>

        <div v-else class="text-[var(--color-text-muted)]">
          <p>准备加入…</p>
        </div>
      </div>
    </UiCard>
  </div>
</template>
