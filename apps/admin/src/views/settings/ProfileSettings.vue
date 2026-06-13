<script setup lang="ts">
// 个人设置：头像 / 基本资料 / 修改密码，所有登录用户可用。
import { computed, onMounted, ref } from 'vue'
import { UserRound, Save, Upload, Trash2, KeyRound } from 'lucide-vue-next'
import { UiButton, UiInput, UiCard, UiAvatar, toast } from '@/ui'
import { updateMe, changePassword } from '@/api/auth'
import { uploadInlineImage } from '@/api/uploads'
import { useAuthStore } from '@/stores/auth'

const auth = useAuthStore()

// ---- 头像 ----
const fileInput = ref<HTMLInputElement | null>(null)
const uploading = ref(false)

function pickAvatar() {
  fileInput.value?.click()
}

async function onAvatarChosen(e: Event) {
  const file = (e.target as HTMLInputElement).files?.[0]
  // 立即复位：同一文件再次选择也能触发 change（含非图片早退路径）
  if (fileInput.value) fileInput.value.value = ''
  if (!file) return
  if (!file.type.startsWith('image/')) {
    toast.warning('请选择图片文件')
    return
  }
  uploading.value = true
  try {
    const { url } = await uploadInlineImage(file)
    await updateMe({ avatar_url: url })
    await auth.fetchMe()
    toast.success('头像已更新')
  } finally {
    uploading.value = false
  }
}

async function removeAvatar() {
  await updateMe({ avatar_url: '' })
  await auth.fetchMe()
  toast.success('头像已移除')
}

// ---- 基本资料 ----
const draftName = ref(auth.user?.display_name ?? '')
const draftEmail = ref(auth.user?.email ?? '')
const savingProfile = ref(false)

// 整页刷新/直链进入时 auth.user 尚未恢复：先拉 me 再回填，避免表单空+dirty 误判
onMounted(async () => {
  if (!auth.user) {
    try {
      await auth.fetchMe()
    } catch {
      /* 401 由 axios 拦截器接管跳登录 */
    }
  }
  draftName.value = auth.user?.display_name ?? ''
  draftEmail.value = auth.user?.email ?? ''
})

const profileDirty = computed(
  () =>
    draftName.value.trim() !== (auth.user?.display_name ?? '') ||
    draftEmail.value.trim() !== (auth.user?.email ?? ''),
)

async function saveProfile() {
  const name = draftName.value.trim()
  const email = draftEmail.value.trim()
  if (!name) {
    toast.warning('显示名不能为空')
    return
  }
  if (!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(email)) {
    toast.warning('邮箱格式不正确')
    return
  }
  savingProfile.value = true
  try {
    await updateMe({ display_name: name, email })
    await auth.fetchMe()
    toast.success('资料已保存')
  } finally {
    savingProfile.value = false
  }
}

// ---- 修改密码 ----
const oldPw = ref('')
const newPw = ref('')
const newPw2 = ref('')
const savingPw = ref(false)

async function savePassword() {
  if (!oldPw.value) {
    toast.warning('请输入旧密码')
    return
  }
  if (newPw.value.length < 6 || newPw.value.length > 64) {
    toast.warning('新密码长度须为 6~64 位')
    return
  }
  if (newPw.value !== newPw2.value) {
    toast.warning('两次输入的新密码不一致')
    return
  }
  savingPw.value = true
  try {
    await changePassword(oldPw.value, newPw.value)
    oldPw.value = ''
    newPw.value = ''
    newPw2.value = ''
    toast.success('密码已修改')
  } finally {
    savingPw.value = false
  }
}
</script>

<template>
  <div class="mx-auto max-w-3xl p-6 space-y-6">
    <header class="flex items-center gap-2">
      <UserRound :size="20" class="text-[var(--color-primary)]" />
      <div>
        <h1 class="text-lg font-semibold text-[var(--color-text)]">个人设置</h1>
        <p class="text-xs text-[var(--color-text-faint)]">头像、资料与登录密码</p>
      </div>
    </header>

    <!-- 头像 -->
    <UiCard>
      <div class="p-4 flex items-center gap-4">
        <UiAvatar
          :name="auth.user?.display_name ?? auth.user?.username"
          :src="auth.user?.avatar_url"
          :size="64"
        />
        <div class="space-y-2">
          <div class="flex items-center gap-2">
            <UiButton size="sm" variant="outline" :loading="uploading" @click="pickAvatar">
              <Upload :size="14" /> 上传新头像
            </UiButton>
            <UiButton
              v-if="auth.user?.avatar_url"
              size="sm"
              variant="secondary"
              @click="removeAvatar"
            >
              <Trash2 :size="14" /> 移除
            </UiButton>
          </div>
          <p class="text-xs text-[var(--color-text-faint)]">支持 PNG/JPG/WebP 等图片，最大 20MB</p>
          <input
            ref="fileInput"
            type="file"
            accept="image/*"
            class="hidden"
            @change="onAvatarChosen"
          />
        </div>
      </div>
    </UiCard>

    <!-- 基本资料 -->
    <UiCard>
      <div class="p-4 space-y-3">
        <span class="font-semibold text-[var(--color-text)]">基本资料</span>
        <div class="grid grid-cols-2 gap-3">
          <div>
            <label class="block text-xs text-[var(--color-text-faint)] mb-1">显示名</label>
            <UiInput v-model="draftName" placeholder="团队里显示的名字" />
          </div>
          <div>
            <label class="block text-xs text-[var(--color-text-faint)] mb-1">邮箱（接收通知邮件）</label>
            <UiInput v-model="draftEmail" type="email" placeholder="you@example.com" />
          </div>
        </div>
        <div class="text-xs text-[var(--color-text-faint)]">
          登录用户名：<span class="font-mono">{{ auth.user?.username }}</span>（不可修改）
        </div>
        <div class="flex justify-end">
          <UiButton
            variant="primary"
            size="sm"
            :loading="savingProfile"
            :disabled="!profileDirty"
            @click="saveProfile"
          >
            <Save :size="14" /> 保存资料
          </UiButton>
        </div>
      </div>
    </UiCard>

    <!-- 修改密码 -->
    <UiCard>
      <div class="p-4 space-y-3">
        <span class="font-semibold text-[var(--color-text)] inline-flex items-center gap-1.5">
          <KeyRound :size="14" /> 修改密码
        </span>
        <div class="grid grid-cols-3 gap-3">
          <div>
            <label class="block text-xs text-[var(--color-text-faint)] mb-1">旧密码</label>
            <UiInput v-model="oldPw" type="password" placeholder="当前密码" />
          </div>
          <div>
            <label class="block text-xs text-[var(--color-text-faint)] mb-1">新密码</label>
            <UiInput v-model="newPw" type="password" placeholder="6~64 位" />
          </div>
          <div>
            <label class="block text-xs text-[var(--color-text-faint)] mb-1">确认新密码</label>
            <UiInput v-model="newPw2" type="password" placeholder="再输一遍" />
          </div>
        </div>
        <p class="text-xs text-[var(--color-text-faint)]">
          忘记旧密码？请联系系统管理员在「用户管理」中为你重置。
        </p>
        <div class="flex justify-end">
          <UiButton variant="primary" size="sm" :loading="savingPw" @click="savePassword">
            <Save :size="14" /> 修改密码
          </UiButton>
        </div>
      </div>
    </UiCard>
  </div>
</template>
