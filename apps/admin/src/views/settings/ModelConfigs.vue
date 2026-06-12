<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { Plus, Trash2, Pencil, Boxes } from 'lucide-vue-next'
import {
  UiButton, UiInput, UiCard, UiBadge, UiSelect, UiDialog,
  toast, confirmDialog, type SelectOption,
} from '@/ui'
import {
  listProviders, listModels, createModel, updateModel, deleteModel, getProviderModels,
  type LlmProvider, type ModelConfig, type ModelInput,
} from '@/api/llmAdmin'

const providers = ref<LlmProvider[]>([])
const models = ref<ModelConfig[]>([])
const loading = ref(false)
const dialogOpen = ref(false)
const editingId = ref<number | null>(null)
const submitting = ref(false)
const form = ref<ModelInput>({ task_type: 'work_item_draft', provider_id: 0, model_name: '', temperature: 0.7, max_tokens: 2048, is_active: true })

const TASK_TYPE_OPTIONS: SelectOption[] = [
  { label: '工作项起草 (work_item_draft)', value: 'work_item_draft' },
  { label: '需求拆解 (work_item_breakdown)', value: 'work_item_breakdown' },
]
const providerOptions = computed<SelectOption[]>(() => providers.value.map((p) => ({ label: `${p.name} (${p.protocol})`, value: p.id })))
const providerName = (id: number) => providers.value.find((p) => p.id === id)?.name ?? `#${id}`

/** 当前选中供应商的可用模型（从其 /models 实时拉取）；空 = 拉取失败/未选，退化手填 */
const modelOptions = ref<string[]>([])

watch(
  () => form.value.provider_id,
  async (pid) => {
    modelOptions.value = []
    if (!pid) return
    // 新建绑定且模型名还空着：带出该供应商的默认模型
    if (editingId.value === null && !form.value.model_name) {
      form.value.model_name = providers.value.find((p) => p.id === pid)?.preferred_model ?? ''
    }
    try {
      modelOptions.value = await getProviderModels(pid)
    } catch {
      modelOptions.value = []
    }
  },
)

function modelNameOptions(): SelectOption[] {
  const list = [...modelOptions.value]
  const cur = form.value.model_name
  if (cur && !list.includes(cur)) list.unshift(cur) // 手填/历史值不在列表也可见
  return list.map((m) => ({ label: m, value: m }))
}

async function load() {
  loading.value = true
  try {
    ;[providers.value, models.value] = await Promise.all([listProviders(), listModels()])
  } finally { loading.value = false }
}

function openCreate() {
  editingId.value = null
  form.value = { task_type: 'work_item_draft', provider_id: providers.value[0]?.id ?? 0, model_name: '', temperature: 0.7, max_tokens: 2048, is_active: true }
  dialogOpen.value = true
}
function openEdit(m: ModelConfig) {
  editingId.value = m.id
  form.value = { task_type: m.task_type, provider_id: m.provider_id, model_name: m.model_name, temperature: m.temperature, max_tokens: m.max_tokens, is_active: m.is_active }
  dialogOpen.value = true
}

async function onSubmit() {
  if (!form.value.provider_id) { toast.warning('请选择供应商'); return }
  if (!form.value.model_name.trim()) { toast.warning('请填写模型名'); return }
  const payload: ModelInput = {
    ...form.value,
    temperature: Number(form.value.temperature),
    max_tokens: form.value.max_tokens == null || `${form.value.max_tokens}` === '' ? null : Number(form.value.max_tokens),
  }
  submitting.value = true
  try {
    if (editingId.value === null) await createModel(payload)
    else await updateModel(editingId.value, payload)
    dialogOpen.value = false
    await load()
    toast.success('已保存')
  } finally { submitting.value = false }
}

async function onDelete(m: ModelConfig) {
  const ok = await confirmDialog({ title: '删除模型配置', message: `确定删除「${m.model_name}」的绑定？`, confirmText: '删除' })
  if (!ok) return
  await deleteModel(m.id)
  await load()
  toast.success('已删除')
}

onMounted(load)
</script>

<template>
  <div class="mx-auto max-w-3xl p-6 space-y-6">
    <header class="flex items-center justify-between">
      <div class="flex items-center gap-2">
        <Boxes :size="20" class="text-[var(--color-primary)]" />
        <h1 class="text-lg font-semibold text-[var(--color-text)]">模型配置</h1>
      </div>
      <UiButton variant="primary" :disabled="providers.length === 0" @click="openCreate"><Plus :size="14" /> 新建绑定</UiButton>
    </header>
    <p class="text-sm text-[var(--color-text-faint)]">
      把「任务类型」绑定到某个供应商的具体模型。工作项 AI 起草用 task_type=work_item_draft，AI
      需求拆解用 task_type=work_item_breakdown；同一类型多条启用绑定时取最新一条。
    </p>
    <p v-if="providers.length === 0" class="text-sm text-[var(--color-warning,#b45309)]">请先到「LLM 供应商」创建至少一个供应商。</p>

    <div class="space-y-2">
      <div v-if="loading" class="text-sm text-[var(--color-text-faint)]">加载中…</div>
      <div v-else-if="models.length === 0" class="text-sm text-[var(--color-text-faint)]">还没有模型绑定。</div>
      <UiCard v-for="m in models" :key="m.id">
        <div class="flex items-center justify-between p-4">
          <div class="space-y-1">
            <div class="flex items-center gap-2">
              <span class="font-medium text-[var(--color-text)]">{{ m.model_name }}</span>
              <UiBadge>{{ m.task_type }}</UiBadge>
              <UiBadge v-if="!m.is_active">已停用</UiBadge>
            </div>
            <div class="text-xs text-[var(--color-text-faint)]">
              供应商 {{ providerName(m.provider_id) }} · temp {{ m.temperature }} · max_tokens {{ m.max_tokens ?? '默认' }}
            </div>
          </div>
          <div class="flex items-center gap-2">
            <UiButton size="sm" variant="outline" @click="openEdit(m)"><Pencil :size="14" /> 编辑</UiButton>
            <UiButton size="sm" variant="danger" @click="onDelete(m)"><Trash2 :size="14" /> 删除</UiButton>
          </div>
        </div>
      </UiCard>
    </div>

    <UiDialog v-model:open="dialogOpen" :title="editingId === null ? '新建模型绑定' : '编辑模型绑定'">
      <div class="space-y-3">
        <div>
          <label class="block text-xs text-[var(--color-text-faint)] mb-1">任务类型</label>
          <UiSelect v-model="form.task_type" :options="TASK_TYPE_OPTIONS" />
        </div>
        <div>
          <label class="block text-xs text-[var(--color-text-faint)] mb-1">供应商</label>
          <UiSelect v-model="form.provider_id" :options="providerOptions" placeholder="选择供应商" />
        </div>
        <div>
          <label class="block text-xs text-[var(--color-text-faint)] mb-1">
            模型名{{ modelOptions.length > 0 ? `（已从供应商拉到 ${modelOptions.length} 个可选）` : '' }}
          </label>
          <UiSelect
            v-if="modelOptions.length > 0"
            v-model="form.model_name"
            :options="modelNameOptions()"
            placeholder="从供应商模型列表选择"
          />
          <UiInput
            v-else
            v-model="form.model_name"
            placeholder="如 deepseek-chat / claude-sonnet-4-6（选定供应商后自动拉取列表）"
          />
        </div>
        <div class="flex gap-3">
          <div class="flex-1">
            <label class="block text-xs text-[var(--color-text-faint)] mb-1">temperature</label>
            <UiInput v-model="form.temperature" type="number" placeholder="0.7" />
          </div>
          <div class="flex-1">
            <label class="block text-xs text-[var(--color-text-faint)] mb-1">max_tokens (可空)</label>
            <UiInput v-model="form.max_tokens" type="number" placeholder="2048" />
          </div>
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
