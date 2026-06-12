<script setup lang="ts">
// 系统参数（super_admin）：通用全局配置，当前仅 AI 限流一项。
import { computed, onMounted, ref } from 'vue'
import { SlidersHorizontal, Save } from 'lucide-vue-next'
import { UiButton, UiInput, UiCard, UiBadge, toast } from '@/ui'
import { getSystemSettings, putSystemSetting, KEY_AI_RATE_LIMIT } from '@/api/systemSettings'

const loading = ref(false)
const saving = ref(false)
/** 已保存值（缺省 0 = 不限流） */
const saved = ref(0)
/** 编辑中的值（UiInput 给字符串，保存时转数字） */
const draft = ref<string | number>(0)

const dirty = computed(() => Number(draft.value) !== saved.value)
const limitOn = computed(() => saved.value > 0)

async function load() {
  loading.value = true
  try {
    const all = await getSystemSettings()
    saved.value = Number(all[KEY_AI_RATE_LIMIT] ?? 0) || 0
    draft.value = saved.value
  } finally {
    loading.value = false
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

    <UiCard v-else>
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
