<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { Building2, CheckCircle, Loader2, Users } from 'lucide-vue-next'
import { UiButton, UiCard, toast } from '@/ui'
import { useAuthStore } from '@/stores/auth'
import { joinOrganization, getInviteInfo, type InviteInfo } from '@/api/organizations'

const route = useRoute()
const router = useRouter()
const auth = useAuthStore()

const code = (route.query.code as string) || ''
const loading = ref(true)
const joining = ref(false)
const switching = ref(false)
const error = ref('')
const info = ref<InviteInfo | null>(null)

// 判断当前用户是否已是目标组织成员
const alreadyMember = computed(() => {
  if (!info.value?.valid) return false
  return auth.organizations.some((org) => org.id === info.value!.org_id)
})

async function init() {
  if (!code) {
    error.value = '缺少邀请码'
    loading.value = false
    return
  }

  if (!auth.isAuthenticated) {
    // 未登录 → 跳转注册页并携带邀请码
    router.replace({ name: 'register', query: { invite_code: code } })
    return
  }

  // 已登录：先查邀请信息
  try {
    info.value = await getInviteInfo(code)
    if (!info.value.valid) {
      error.value = info.value.reason || '邀请码无效'
    }
  } catch {
    error.value = '无法加载邀请信息，请检查链接是否有效'
  } finally {
    loading.value = false
  }
}

async function doSwitch() {
  switching.value = true
  try {
    await auth.switchOrg(info.value!.org_id)
    toast.success(`已切换到「${info.value!.org_name}」`)
    router.replace({ name: 'workspace' })
  } catch {
    toast.error('切换失败')
  } finally {
    switching.value = false
  }
}

async function doAccept() {
  joining.value = true
  error.value = ''
  try {
    const result = await joinOrganization(code)
    const orgName = info.value!.org_name
    toast.success(`已加入「${orgName}」`)
    await auth.switchOrg(result.org_id)
    router.replace({ name: 'workspace' })
  } catch (e: unknown) {
    const err = e as { response?: { status?: number; data?: { message?: string } }; message?: string }
    error.value = err?.response?.data?.message ?? err?.message ?? '加入失败，邀请码可能已失效'
  } finally {
    joining.value = false
  }
}

onMounted(init)
</script>

<template>
  <div class="min-h-screen flex items-center justify-center bg-[var(--color-surface)] p-4">
    <UiCard class="w-full max-w-md">
      <template #header>
        <div class="flex items-center gap-2">
          <Users :size="18" class="text-[var(--color-primary)]" />
          <span class="font-semibold">加入团队</span>
        </div>
      </template>

      <!-- 加载中 -->
      <div v-if="loading" class="py-10 text-center">
        <Loader2 :size="28" class="mx-auto animate-spin text-[var(--color-primary)] mb-3" />
        <p class="text-[var(--color-text-muted)] text-sm">正在验证邀请…</p>
      </div>

      <!-- 加载失败（网络错误等） -->
      <div v-else-if="!info && error" class="py-8 text-center space-y-4">
        <div class="flex justify-center">
          <div class="flex h-14 w-14 items-center justify-center rounded-full bg-red-100 dark:bg-red-900/30">
            <span class="text-2xl">😞</span>
          </div>
        </div>
        <p class="text-[var(--color-danger)] font-medium">{{ error }}</p>
        <UiButton variant="secondary" @click="router.push({ name: 'workspace' })">
          返回工作台
        </UiButton>
      </div>

      <!-- 无效邀请 -->
      <div v-else-if="info && !info.valid" class="py-8 text-center space-y-4">
        <div class="flex justify-center">
          <div class="flex h-14 w-14 items-center justify-center rounded-full bg-red-100 dark:bg-red-900/30">
            <span class="text-2xl">😞</span>
          </div>
        </div>
        <div>
          <p class="text-[var(--color-danger)] font-medium">{{ info.reason || '邀请码无效' }}</p>
          <p class="text-[var(--color-text-muted)] text-sm mt-1">请联系团队管理员获取新的邀请链接</p>
        </div>
        <UiButton variant="secondary" @click="router.push({ name: 'workspace' })">
          返回工作台
        </UiButton>
      </div>

      <!-- 已是成员 -->
      <div v-else-if="info?.valid && alreadyMember" class="py-8 text-center space-y-5">
        <div class="flex justify-center">
          <div class="flex h-14 w-14 items-center justify-center rounded-full bg-green-100 dark:bg-green-900/30">
            <CheckCircle :size="28" class="text-green-500" />
          </div>
        </div>
        <div>
          <p class="text-[var(--color-text-muted)] text-sm">您已经是</p>
          <p class="text-xl font-bold text-[var(--color-text)] mt-0.5">{{ info.org_name }}</p>
          <p class="text-[var(--color-text-muted)] text-sm mt-0.5">的成员了，无需重复加入</p>
        </div>
        <div class="flex items-center justify-center gap-3 pt-2">
          <UiButton
            variant="primary"
            size="lg"
            :loading="switching"
            @click="doSwitch"
          >
            进入该团队
          </UiButton>
          <UiButton
            variant="ghost"
            @click="router.push({ name: 'workspace' })"
          >
            返回工作台
          </UiButton>
        </div>
      </div>

      <!-- 有效邀请：确认卡片 -->
      <div v-else-if="info?.valid && !alreadyMember" class="py-6 text-center space-y-5">
        <div class="flex justify-center">
          <div class="flex h-14 w-14 items-center justify-center rounded-full bg-[var(--color-primary)]/10">
            <Building2 :size="28" class="text-[var(--color-primary)]" />
          </div>
        </div>

        <div>
          <p class="text-[var(--color-text-muted)] text-sm">你被邀请加入</p>
          <p class="text-xl font-bold text-[var(--color-text)] mt-0.5">{{ info.org_name }}</p>
        </div>

        <div class="flex items-center justify-center gap-2 text-[var(--color-text-muted)] text-xs">
          <CheckCircle :size="13" class="text-green-500" />
          <span>以 <strong class="text-[var(--color-text)]">{{ auth.user?.display_name }}</strong> 的身份加入</span>
        </div>

        <!-- 加入错误 -->
        <div v-if="error" class="text-[var(--color-danger)] text-sm">{{ error }}</div>

        <div class="flex items-center justify-center gap-3 pt-2">
          <UiButton
            variant="primary"
            size="lg"
            :loading="joining"
            @click="doAccept"
          >
            接受邀请
          </UiButton>
          <UiButton
            variant="ghost"
            @click="router.push({ name: 'workspace' })"
          >
            暂不加入
          </UiButton>
        </div>
      </div>
    </UiCard>
  </div>
</template>
