<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { Trash2, Plus, KeyRound, Copy } from 'lucide-vue-next'
import { UiButton, UiInput, UiCard, UiBadge, toast, confirmDialog } from '@/ui'
import {
  listGitTokens,
  createGitToken,
  deleteGitToken,
  type GitToken,
} from '@/api/gitTokens'

const tokens = ref<GitToken[]>([])
const loading = ref(false)
const newName = ref('')
const creating = ref(false)
const justCreated = ref<string | null>(null)
const deletingId = ref<number | null>(null)

async function load() {
  loading.value = true
  try {
    tokens.value = await listGitTokens()
  } finally {
    loading.value = false
  }
}

async function onCreate() {
  const name = newName.value.trim()
  if (!name) {
    toast.warning('请填写令牌名称')
    return
  }
  creating.value = true
  try {
    const created = await createGitToken(name)
    justCreated.value = created.plaintext
    newName.value = ''
    await load()
    toast.success('已创建令牌，请立即复制保存（仅显示一次）')
  } finally {
    creating.value = false
  }
}

async function onCopy() {
  if (!justCreated.value) return
  try {
    await navigator.clipboard.writeText(justCreated.value)
    toast.success('已复制到剪贴板')
  } catch {
    toast.warning('复制失败，请手动选中令牌文本复制')
  }
}

async function onDelete(t: GitToken) {
  if (deletingId.value !== null) return
  const ok = await confirmDialog({
    title: '吊销令牌',
    message: `确定吊销「${t.name}」？使用该令牌的 git 操作将立即失效。`,
    confirmText: '吊销',
  })
  if (!ok) return
  deletingId.value = t.id
  try {
    await deleteGitToken(t.id)
    await load()
    toast.success('已吊销')
  } finally {
    deletingId.value = null
  }
}

function fmt(s: string | null): string {
  return s ? new Date(s).toLocaleString('zh-CN') : '—'
}

onMounted(load)
</script>

<template>
  <div class="mx-auto max-w-3xl p-6 space-y-6">
    <header class="flex items-center gap-2">
      <KeyRound :size="20" class="text-[var(--color-primary)]" />
      <h1 class="text-lg font-semibold text-[var(--color-text)]">Git 访问令牌</h1>
    </header>
    <p class="text-sm text-[var(--color-text-faint)]">
      用于 git clone / push 的个人访问令牌（PAT）。git 操作时用户名任意，密码填令牌。
    </p>

    <UiCard>
      <div class="flex items-end gap-3 p-4">
        <div class="flex-1">
          <label class="block text-xs text-[var(--color-text-faint)] mb-1">令牌名称</label>
          <UiInput v-model="newName" placeholder="如 我的笔记本" @keyup.enter="onCreate" />
        </div>
        <UiButton variant="primary" :loading="creating" @click="onCreate">
          <Plus :size="14" /> 新建令牌
        </UiButton>
      </div>
      <div
        v-if="justCreated"
        class="mx-4 mb-4 p-3 rounded-md bg-[var(--color-surface-soft)] border border-[var(--color-border)]"
      >
        <div class="text-xs text-[var(--color-text-faint)] mb-1">
          请立即复制，关闭后无法再次查看：
        </div>
        <div class="flex items-center gap-2">
          <code class="flex-1 text-sm break-all text-[var(--color-text)]">{{ justCreated }}</code>
          <UiButton size="sm" variant="outline" @click="onCopy">
            <Copy :size="14" /> 复制
          </UiButton>
        </div>
      </div>
    </UiCard>

    <div class="space-y-2">
      <div v-if="loading" class="text-sm text-[var(--color-text-faint)]">加载中…</div>
      <div v-else-if="tokens.length === 0" class="text-sm text-[var(--color-text-faint)]">
        还没有令牌。
      </div>
      <UiCard v-for="t in tokens" :key="t.id">
        <div class="flex items-center justify-between p-4">
          <div class="space-y-1">
            <div class="flex items-center gap-2">
              <span class="font-medium text-[var(--color-text)]">{{ t.name }}</span>
              <UiBadge>{{ t.token_prefix }}…</UiBadge>
            </div>
            <div class="text-xs text-[var(--color-text-faint)]">
              创建于 {{ fmt(t.created_at) }} · 最近使用 {{ fmt(t.last_used_at) }} ·
              过期 {{ fmt(t.expires_at) }}
            </div>
          </div>
          <UiButton size="sm" variant="danger" :loading="deletingId === t.id" @click="onDelete(t)">
            <Trash2 :size="14" /> 吊销
          </UiButton>
        </div>
      </UiCard>
    </div>
  </div>
</template>
