<script setup lang="ts">
// 对齐 amis-ai：从「列表 + 新增绑定」改为「按功能分槽位」。
// - 固定槽位卡片，对应业务侧已知的全部 task_type
// - 每个槽位最多 1 条激活配置（后端 partial unique index + 保存时自动停用旧配置兜底）
// - 卡片内：选供应商 → 选/输入模型 → 温度滑杆 → max_tokens → 保存；没有「新增」按钮
import { onMounted, reactive, ref } from 'vue'
import { Boxes, Save, Trash2 } from 'lucide-vue-next'
import { UiButton, UiInput, UiCard, UiBadge, UiSelect, toast, confirmDialog, type SelectOption } from '@/ui'
import { errMsg } from '@/api/client'
import {
  listProviders, listModels, createModel, updateModel, deleteModel, getProviderModels,
  type LlmProvider, type ModelConfig,
} from '@/api/llmAdmin'

interface SlotMeta {
  key: string
  title: string
  desc: string
}

const TASK_SLOTS: SlotMeta[] = [
  {
    key: 'work_item_draft',
    title: '工作项起草',
    desc: '工作项弹窗「AI 起草」：一句话生成结构化工作项（标题/描述/验收标准）',
  },
  {
    key: 'work_item_breakdown',
    title: '需求拆解',
    desc: 'Story 详情「AI 拆解」：把用户故事流式拆成 Task / Bug 子任务清单',
  },
  {
    key: 'pr_summary',
    title: 'PR 评审摘要',
    desc: 'PR 详情「AI 摘要」：根据标题/描述/代码 diff 流式产出变更摘要 + 风险 + 评审建议',
  },
  {
    key: 'design_assist',
    title: '设计 AI 助手',
    desc: 'OpenPencil 设计画布「AI 助手」：对话式生成/修改高保真 UI（经 Worksy LLM 代理，真实 key 不出后端）',
  },
  {
    key: 'ai_chat',
    title: 'AI 聊天',
    desc: 'AI 对话页「文本聊天」智能体：多轮对话，SSE 流式回复（Agnes 2.0 Flash）',
  },
  {
    key: 'ai_image',
    title: 'AI 图片生成',
    desc: 'AI 对话页「图片生成」智能体：文生图 / 图生图，同步返回图片 URL（Agnes Image 2.1 Flash）',
  },
  {
    key: 'ai_video',
    title: 'AI 视频生成',
    desc: 'AI 对话页「视频生成」智能体：文生视频 / 图生视频，异步创建 + 轮询（Agnes Video V2.0）',
  },
]

interface SlotDraft {
  provider_id: number | null
  model_name: string
  temperature: number
  max_tokens: number | null
  is_active: boolean
}

interface SlotState {
  draft: SlotDraft
  models: string[]
  saving: boolean
}

const providers = ref<LlmProvider[]>([])
const configs = ref<ModelConfig[]>([])
const loading = ref(false)

const slots = reactive<Record<string, SlotState>>(
  Object.fromEntries(
    TASK_SLOTS.map((s) => [
      s.key,
      {
        draft: { provider_id: null, model_name: '', temperature: 0.7, max_tokens: 2048, is_active: true },
        models: [],
        saving: false,
      } satisfies SlotState,
    ]),
  ),
)

const providerOptions = ref<SelectOption[]>([])

/** 槽位当前激活配置：同 task_type 取 id 最大的 active（与后端 selector 取法一致） */
function currentOf(taskType: string): ModelConfig | undefined {
  return configs.value
    .filter((c) => c.task_type === taskType && c.is_active)
    .sort((a, b) => b.id - a.id)[0]
}

async function load() {
  loading.value = true
  try {
    ;[providers.value, configs.value] = await Promise.all([listProviders(), listModels()])
    providerOptions.value = providers.value.map((p) => ({ label: `${p.name} (${p.protocol})`, value: p.id }))
    for (const slot of TASK_SLOTS) {
      const cur = currentOf(slot.key)
      const s = slots[slot.key]
      if (cur) {
        s.draft = {
          provider_id: cur.provider_id,
          model_name: cur.model_name,
          temperature: cur.temperature,
          max_tokens: cur.max_tokens,
          is_active: cur.is_active,
        }
        void loadModels(slot.key, cur.provider_id)
      }
    }
  } finally {
    loading.value = false
  }
}

async function loadModels(slotKey: string, providerId: number) {
  try {
    slots[slotKey].models = await getProviderModels(providerId)
  } catch {
    slots[slotKey].models = []
  }
}

/** 选供应商：模型为空时预填该供应商默认模型，并拉取可选模型列表 */
function onProviderChange(slotKey: string, v: unknown) {
  const pid = Number(v)
  if (!pid) return
  const s = slots[slotKey]
  s.draft.provider_id = pid
  if (!s.draft.model_name) {
    s.draft.model_name = providers.value.find((p) => p.id === pid)?.preferred_model ?? ''
  }
  s.models = []
  void loadModels(slotKey, pid)
}

function modelOptionsOf(slotKey: string): SelectOption[] {
  const s = slots[slotKey]
  const list = [...s.models]
  if (s.draft.model_name && !list.includes(s.draft.model_name)) list.unshift(s.draft.model_name)
  return list.map((m) => ({ label: m, value: m }))
}

function isDirty(slotKey: string): boolean {
  const cur = currentOf(slotKey)
  const d = slots[slotKey].draft
  if (!cur) return d.provider_id !== null || d.model_name.trim() !== ''
  return (
    d.provider_id !== cur.provider_id ||
    d.model_name !== cur.model_name ||
    Math.abs(d.temperature - cur.temperature) > 1e-6 ||
    (d.max_tokens ?? null) !== (cur.max_tokens ?? null) ||
    d.is_active !== cur.is_active
  )
}

async function save(slot: SlotMeta) {
  const s = slots[slot.key]
  if (!s.draft.provider_id) { toast.warning('请选择供应商'); return }
  if (!s.draft.model_name.trim()) { toast.warning('请填写模型名'); return }
  const payload = {
    task_type: slot.key,
    provider_id: s.draft.provider_id,
    model_name: s.draft.model_name.trim(),
    temperature: Number(s.draft.temperature),
    max_tokens: s.draft.max_tokens == null || `${s.draft.max_tokens}` === '' ? null : Number(s.draft.max_tokens),
    is_active: s.draft.is_active,
  }
  s.saving = true
  try {
    const cur = currentOf(slot.key)
    if (cur) await updateModel(cur.id, payload)
    else await createModel(payload)
    toast.success(`「${slot.title}」已保存`)
    await load()
  } finally {
    s.saving = false
  }
}

/** 清除该槽位的模型绑定（彻底删除配置行，区别于「停用」）。 */
async function onClear(slot: SlotMeta) {
  const cur = currentOf(slot.key)
  if (!cur) return
  const ok = await confirmDialog({
    title: '清除绑定',
    message: `确定清除「${slot.title}」的模型绑定？该功能将回到「未配置」状态（如只想临时关闭，去掉「启用」勾选再保存即可）。`,
    confirmText: '清除',
    type: 'danger',
  })
  if (!ok) return
  const s = slots[slot.key]
  s.saving = true
  try {
    await deleteModel(cur.id)
    toast.success(`「${slot.title}」绑定已清除`)
    await load()
    // 重置该槽位草稿为初始态
    s.draft = { provider_id: null, model_name: '', temperature: 0.7, max_tokens: 2048, is_active: true }
    s.models = []
  } catch (e) {
    toast.error(errMsg(e, '清除失败'))
  } finally {
    s.saving = false
  }
}

onMounted(load)
</script>

<template>
  <div class="mx-auto max-w-5xl p-6 space-y-6">
    <header class="flex items-center justify-between">
      <div class="flex items-center gap-2">
        <Boxes :size="20" class="text-[var(--color-primary)]" />
        <div>
          <h1 class="text-lg font-semibold text-[var(--color-text)]">模型配置</h1>
          <p class="text-xs text-[var(--color-text-faint)]">按功能分槽位 · 每个槽位最多 1 条激活</p>
        </div>
      </div>
    </header>

    <div v-if="loading" class="text-sm text-[var(--color-text-faint)]">加载中…</div>

    <UiCard v-else-if="providers.length === 0">
      <div class="p-8 text-center text-sm text-[var(--color-text-faint)]">
        还没有配置任何 LLM 供应商，请先到
        <RouterLink to="/settings/llm-providers" class="text-[var(--color-primary)] hover:underline">
          「供应商管理」
        </RouterLink>
        添加一个。
      </div>
    </UiCard>

    <div v-else class="grid gap-4 md:grid-cols-2">
      <UiCard v-for="slot in TASK_SLOTS" :key="slot.key">
        <div class="p-4 space-y-3">
          <!-- 槽位头：tag + 标题 + 状态角标 -->
          <div class="flex items-center justify-between">
            <div class="flex items-center gap-2">
              <UiBadge>{{ slot.key }}</UiBadge>
              <span class="font-semibold text-[var(--color-text)]">{{ slot.title }}</span>
            </div>
            <UiBadge v-if="!currentOf(slot.key)" class="!text-amber-600">未配置</UiBadge>
            <UiBadge v-else-if="slots[slot.key].draft.is_active" class="!text-emerald-600">已激活</UiBadge>
            <UiBadge v-else>已停用</UiBadge>
          </div>
          <p class="text-xs text-[var(--color-text-faint)] min-h-8">{{ slot.desc }}</p>

          <!-- 供应商 -->
          <div>
            <label class="block text-xs text-[var(--color-text-faint)] mb-1">供应商</label>
            <UiSelect
              :model-value="slots[slot.key].draft.provider_id ?? undefined"
              :options="providerOptions"
              placeholder="选择供应商"
              @update:model-value="(v: unknown) => onProviderChange(slot.key, v)"
            />
          </div>

          <!-- 模型：拉到列表 → 下拉；否则手填 -->
          <div>
            <label class="block text-xs text-[var(--color-text-faint)] mb-1">
              模型{{ slots[slot.key].models.length > 0 ? `（已拉到 ${slots[slot.key].models.length} 个可选）` : '' }}
            </label>
            <UiSelect
              v-if="slots[slot.key].models.length > 0"
              v-model="slots[slot.key].draft.model_name"
              :options="modelOptionsOf(slot.key)"
              placeholder="从供应商模型列表选择"
            />
            <UiInput
              v-else
              v-model="slots[slot.key].draft.model_name"
              placeholder="如 deepseek-chat / claude-sonnet-4-6"
            />
          </div>

          <!-- 温度滑杆 -->
          <div>
            <label class="block text-xs text-[var(--color-text-faint)] mb-1">
              温度（{{ Number(slots[slot.key].draft.temperature).toFixed(1) }}）
            </label>
            <input
              v-model.number="slots[slot.key].draft.temperature"
              type="range"
              min="0"
              max="2"
              step="0.1"
              class="w-full accent-[var(--color-primary)] cursor-pointer"
              :aria-label="`${slot.title}温度`"
            />
            <div class="flex justify-between text-[10px] text-[var(--color-text-faint)]">
              <span>0 精确</span><span>1 平衡</span><span>2 创意</span>
            </div>
          </div>

          <!-- max_tokens -->
          <div>
            <label class="block text-xs text-[var(--color-text-faint)] mb-1">Max Tokens（留空 = 不限制）</label>
            <UiInput v-model="slots[slot.key].draft.max_tokens" type="number" placeholder="2048" />
          </div>

          <!-- 底部：启用 + 清除 + 保存 -->
          <div class="flex items-center justify-between pt-2 border-t border-dashed border-[var(--color-border)]">
            <label class="flex items-center gap-2 text-sm text-[var(--color-text)]">
              <input v-model="slots[slot.key].draft.is_active" type="checkbox" /> 启用
            </label>
            <div class="flex items-center gap-2">
              <UiButton
                v-if="currentOf(slot.key)"
                variant="ghost"
                size="sm"
                class="!text-[var(--color-danger)]"
                :disabled="slots[slot.key].saving"
                @click="onClear(slot)"
              >
                <Trash2 :size="14" /> 清除
              </UiButton>
              <UiButton
                variant="primary"
                size="sm"
                :loading="slots[slot.key].saving"
                :disabled="!isDirty(slot.key)"
                @click="save(slot)"
              >
                <Save :size="14" /> 保存
              </UiButton>
            </div>
          </div>
        </div>
      </UiCard>
    </div>
  </div>
</template>
