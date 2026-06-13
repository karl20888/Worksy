<script setup lang="ts">
// 系统参数（super_admin）：AI 限流 + 注册开关。
import { computed, onMounted, ref } from 'vue'
import { SlidersHorizontal, Save, UserPlus } from 'lucide-vue-next'
import { UiButton, UiInput, UiCard, UiBadge, toast } from '@/ui'
import {
  getSystemSettings,
  putSystemSetting,
  KEY_AI_RATE_LIMIT,
  KEY_REGISTRATION_ENABLED,
} from '@/api/systemSettings'

const loading = ref(false)
const saving = ref(false)
/** 已保存值（缺省 0 = 不限流） */
const saved = ref(0)
/** 编辑中的值（UiInput 给字符串，保存时转数字） */
const draft = ref<string | number>(0)

const dirty = computed(() => Number(draft.value) !== saved.value)
const limitOn = computed(() => saved.value > 0)

/** 注册开关（缺省 true = 开放） */
const regSaved = ref(true)
const regDraft = ref(true)
const regSaving = ref(false)
const regDirty = computed(() => regDraft.value !== regSaved.value)

async function load() {
  loading.value = true
  try {
    const all = await getSystemSettings()
    saved.value = Number(all[KEY_AI_RATE_LIMIT] ?? 0) || 0
    draft.value = saved.value
    regSaved.value = (all[KEY_REGISTRATION_ENABLED] ?? true) !== false
    regDraft.value = regSaved.value
  } finally {
    loading.value = false
  }
}

async function onSaveReg() {
  regSaving.value = true
  try {
    await putSystemSetting(KEY_REGISTRATION_ENABLED, regDraft.value)
    regSaved.value = regDraft.value
    toast.success(regDraft.value ? '已保存：开放注册' : '已保存：注册已关闭，新成员请在用户管理中创建')
  } finally {
    regSaving.value = false
  }
}

async function onSave() {
  const n = Number(draft.value)
  if (!Number.isInteger(n) || n < 0 || n > 10000) {
    toast.warning('请输入 0~10000 的整数（0 = 不限流）')
    return
  }
  saving.value = true
  try {
    await putSystemSetting(KEY_AI_RATE_LIMIT, n)
    saved.value = n
    toast.success(n === 0 ? '已保存：不限流' : `已保存：每用户每分钟最多 ${n} 次`)
  } finally {
    saving.value = false
  }
}

onMounted(load)
</script>

<template>
  <div class="mx-auto max-w-3xl p-6 space-y-6">
    <header class="flex items-center gap-2">
      <SlidersHorizontal :size="20" class="text-[var(--color-primary)]" />
      <div>
        <h1 class="text-lg font-semibold text-[var(--color-text)]">参数设置</h1>
        <p class="text-xs text-[var(--color-text-faint)]">全局系统参数，仅系统管理员可改</p>
      </div>
    </header>

    <div v-if="loading" class="text-sm text-[var(--color-text-faint)]">加载中…</div>

    <UiCard v-if="!loading">
      <div class="p-4 space-y-3">
        <div class="flex items-center justify-between">
          <span class="font-semibold text-[var(--color-text)] inline-flex items-center gap-1.5">
            <UserPlus :size="14" /> 开放注册
          </span>
          <UiBadge v-if="regSaved" class="!text-emerald-600">开放</UiBadge>
          <UiBadge v-else class="!text-[var(--color-text-faint)]">已关闭</UiBadge>
        </div>
        <p class="text-xs text-[var(--color-text-faint)]">
          关闭后新注册一律被拒（接口返回 403，登录页注册入口仍可见但提交会被拦截），
          新成员只能由管理员在 <b>用户管理</b> 中创建。生产环境建议关闭。
        </p>
        <div class="flex items-center justify-between">
          <label class="flex items-center gap-2 text-sm text-[var(--color-text)] cursor-pointer">
            <input v-model="regDraft" type="checkbox" /> 允许任何人自助注册
          </label>
          <UiButton variant="primary" size="sm" :loading="regSaving" :disabled="!regDirty" @click="onSaveReg">
            <Save :size="14" /> 保存
          </UiButton>
        </div>
      </div>
    </UiCard>

    <UiCard v-if="!loading">
      <div class="p-4 space-y-3">
        <div class="flex items-center justify-between">
          <span class="font-semibold text-[var(--color-text)]">AI 调用限流</span>
          <UiBadge v-if="limitOn" class="!text-amber-600">每分钟 {{ saved }} 次</UiBadge>
          <UiBadge v-else class="!text-emerald-600">不限流</UiBadge>
        </div>
        <p class="text-xs text-[var(--color-text-faint)]">
          每个用户每分钟最多发起多少次 AI 调用（工作项起草 + 需求拆解合计）。
          填 <b>0</b> 表示不限流（内部使用的默认姿势）；超限的请求会收到「请求过于频繁」提示。
        </p>
        <div class="flex items-end gap-2">
          <div class="w-44">
            <label class="block text-xs text-[var(--color-text-faint)] mb-1">每用户每分钟上限</label>
            <UiInput v-model="draft" type="number" placeholder="0 = 不限流" />
          </div>
          <UiButton variant="primary" size="sm" :loading="saving" :disabled="!dirty" @click="onSave">
            <Save :size="14" /> 保存
          </UiButton>
        </div>
      </div>
    </UiCard>
  </div>
</template>
