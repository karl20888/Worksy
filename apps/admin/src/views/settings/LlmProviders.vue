<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { Plus, Trash2, Pencil, Cpu, Plug } from 'lucide-vue-next'
import {
  UiButton, UiInput, UiCard, UiBadge, UiSelect, UiDialog,
  toast, confirmDialog, promptDialog, type SelectOption,
} from '@/ui'
import {
  listProviders, createProvider, updateProvider, deleteProvider, testProvider,
  type LlmProvider, type ProviderInput,
} from '@/api/llmAdmin'

const providers = ref<LlmProvider[]>([])
const loading = ref(false)
const dialogOpen = ref(false)
const editingId = ref<number | null>(null)
const submitting = ref(false)
const form = ref<ProviderInput>({ name: '', base_url: '', api_key: '', protocol: 'openai', is_active: true })

const PROTOCOL_OPTIONS: SelectOption[] = [
  { label: 'OpenAI 兼容 (DeepSeek/通义/Ollama…)', value: 'openai' },
  { label: 'Anthropic (Claude)', value: 'anthropic' },
]

async function load() {
  loading.value = true
  try { providers.value = await listProviders() } finally { loading.value = false }
}

function openCreate() {
  editingId.value = null
  form.value = { name: '', base_url: '', api_key: '', protocol: 'openai', is_active: true }
  dialogOpen.value = true
}
function openEdit(p: LlmProvider) {
  editingId.value = p.id
  form.value = { name: p.name, base_url: p.base_url, api_key: '', protocol: p.protocol, is_active: p.is_active }
  dialogOpen.value = true
}

async function onSubmit() {
  if (!form.value.name.trim() || !form.value.base_url.trim()) { toast.warning('请填写名称与 Base URL'); return }
  if (editingId.value === null && !form.value.api_key) { toast.warning('新建时必须填写 API Key'); return }
  submitting.value = true
  try {
    if (editingId.value === null) await createProvider(form.value)
    else await updateProvider(editingId.value, form.value)
    dialogOpen.value = false
    await load()
    toast.success('已保存')
  } finally { submitting.value = false }
}

async function onDelete(p: LlmProvider) {
  const ok = await confirmDialog({ title: '删除供应商', message: `确定删除「${p.name}」？绑定它的模型配置会失效。`, confirmText: '删除' })
  if (!ok) return
  await deleteProvider(p.id)
  await load()
  toast.success('已删除')
}

async function onTest(p: LlmProvider) {
  const model = await promptDialog({ title: '测试连接', message: `用哪个模型测试「${p.name}」？`, placeholder: '如 deepseek-chat' })
  if (!model) return
  const r = await testProvider(p.id, model)
  if (r.ok) toast.success('连接成功')
  else toast.error(`失败：${r.message ?? '未知错误'}`)
}

onMounted(load)
</script>

<template>
  <div class="mx-auto max-w-3xl p-6 space-y-6">
    <header class="flex items-center justify-between">
      <div class="flex items-center gap-2">
        <Cpu :size="20" class="text-[var(--color-primary)]" />
        <h1 class="text-lg font-semibold text-[var(--color-text)]">LLM 供应商</h1>
      </div>
      <UiButton variant="primary" @click="openCreate"><Plus :size="14" /> 新建供应商</UiButton>
    </header>
    <p class="text-sm text-[var(--color-text-faint)]">
      配置 LLM 服务来源。protocol 决定调用协议：openai 兼容（含本地 Ollama）或 anthropic。
    </p>

    <div class="space-y-2">
      <div v-if="loading" class="text-sm text-[var(--color-text-faint)]">加载中…</div>
      <div v-else-if="providers.length === 0" class="text-sm text-[var(--color-text-faint)]">还没有供应商。</div>
      <UiCard v-for="p in providers" :key="p.id">
        <div class="flex items-center justify-between p-4">
          <div class="space-y-1">
            <div class="flex items-center gap-2">
              <span class="font-medium text-[var(--color-text)]">{{ p.name }}</span>
              <UiBadge>{{ p.protocol }}</UiBadge>
              <UiBadge v-if="!p.is_active">已停用</UiBadge>
            </div>
            <div class="text-xs text-[var(--color-text-faint)]">{{ p.base_url }}</div>
          </div>
          <div class="flex items-center gap-2">
            <UiButton size="sm" variant="outline" @click="onTest(p)"><Plug :size="14" /> 测试</UiButton>
            <UiButton size="sm" variant="outline" @click="openEdit(p)"><Pencil :size="14" /> 编辑</UiButton>
            <UiButton size="sm" variant="danger" @click="onDelete(p)"><Trash2 :size="14" /> 删除</UiButton>
          </div>
        </div>
      </UiCard>
    </div>

    <UiDialog v-model:open="dialogOpen" :title="editingId === null ? '新建供应商' : '编辑供应商'">
      <div class="space-y-3">
        <div>
          <label class="block text-xs text-[var(--color-text-faint)] mb-1">名称</label>
          <UiInput v-model="form.name" placeholder="如 DeepSeek 官方" />
        </div>
        <div>
          <label class="block text-xs text-[var(--color-text-faint)] mb-1">协议</label>
          <UiSelect v-model="form.protocol" :options="PROTOCOL_OPTIONS" />
        </div>
        <div>
          <label class="block text-xs text-[var(--color-text-faint)] mb-1">Base URL</label>
          <UiInput v-model="form.base_url" placeholder="https://api.deepseek.com" />
        </div>
        <div>
          <label class="block text-xs text-[var(--color-text-faint)] mb-1">
            API Key{{ editingId !== null ? '（留空=不修改）' : '' }}
          </label>
          <UiInput v-model="form.api_key" type="password" placeholder="sk-..." />
        </div>
        <label class="flex items-center gap-2 text-sm text-[var(--color-text)]">
          <input type="checkbox" v-model="form.is_active" /> 启用
        </label>
        <div class="flex justify-end gap-2 pt-2">
          <UiButton variant="secondary" @click="dialogOpen = false">取消</UiButton>
          <UiButton variant="primary" :loading="submitting" @click="onSubmit">保存</UiButton>
        </div>
      </div>
    </UiDialog>
  </div>
</template>
