<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from 'vue'
import { Sparkles, Trash2, Loader2 } from 'lucide-vue-next'
import { UiDialog, UiButton, UiInput, UiSelect, UiTextarea, toast, type SelectOption } from '@/ui'
import { streamBreakdown, type SubTaskDraft } from '@/api/ai'
import { batchCreateWorkItems, type BatchItemInput } from '@/api/workItems'

const props = defineProps<{
  open: boolean
  storyId: number
  storyTitle: string
}>()
const emit = defineEmits<{
  (e: 'update:open', v: boolean): void
  (e: 'created'): void
}>()

interface Row {
  /** 行稳定 key：流式追加 + 可删行，禁用 index 作 key */
  id: string
  checked: boolean
  type: string
  title: string
  description?: string
  priority?: string
  story_point: number | null
  extras?: Record<string, unknown> | null
}

const hint = ref('')
const loading = ref(false)
const creating = ref(false)
const rows = ref<Row[]>([])
/** 勾选且有标题的行数：按钮可用态、文案与 onCreate 过滤三者一致 */
const pickedCount = computed(() => rows.value.filter((r) => r.checked && r.title.trim()).length)
let abortCtrl: AbortController | null = null

const PRIORITIES = ['p0', 'p1', 'p2', 'p3']

/** 行唯一 id：不可用 crypto.randomUUID——HTTP+IP 访问（非安全上下文）时该 API 不存在，
 *  onItem 会当场 TypeError 致行永远为 0（WSL IP 访问实测踩坑）。组件内自增足够唯一。 */
let rowSeq = 0
const nextRowId = () => `r${Date.now().toString(36)}-${++rowSeq}`

const TYPE_OPTIONS: SelectOption[] = [
  { label: 'Task', value: 'task' },
  { label: 'Bug', value: 'bug' },
]

/** 故事点容错：仅接受斐波那契合法值，其余归 null */
function toPoint(v: unknown): number | null {
  const n = Number(v)
  return [1, 2, 3, 5, 8, 13, 21].includes(n) ? n : null
}

async function onBreakdown() {
  if (loading.value) return // 防重复点击：两条流的结果会混进同一清单
  abortCtrl?.abort()
  loading.value = true
  rows.value = []
  abortCtrl = new AbortController()
  try {
    await streamBreakdown(
      { story_id: props.storyId, hint: hint.value.trim() || undefined },
      {
        onItem: (it: SubTaskDraft) => {
          rows.value.push({
            id: nextRowId(),
            checked: true,
            type: it.type === 'bug' ? 'bug' : 'task',
            title: it.title ?? '',
            description: it.description,
            // 白名单容错：模型偶发给 high/P1 之类非法值时归空，后端默认 p2
            priority: PRIORITIES.includes(it.priority ?? '') ? it.priority : undefined,
            story_point: toPoint(it.story_point),
            extras: it.extras ?? null,
          })
        },
        onDone: (count: number) => {
          loading.value = false
          // done 是业务层的明确终点：主动收流，双保险杜绝库层重连
          abortCtrl?.abort()
          if (count === 0) {
            toast.warning('AI 没有拆出可用的子任务，换个拆解提示再试试')
          }
        },
        onError: (m: string) => {
          loading.value = false
          toast.error(`拆解失败：${m}`)
        },
      },
      abortCtrl.signal,
    )
  } catch {
    /* onError 已提示；中止(abort)也会走到这里，静默即可 */
  } finally {
    loading.value = false
    abortCtrl = null
  }
}

async function onCreate() {
  const picked = rows.value.filter((r) => r.checked && r.title.trim())
  if (picked.length === 0) {
    toast.warning('请至少勾选一条有标题的子任务')
    return
  }
  const items: BatchItemInput[] = picked.map((r) => ({
    type: r.type === 'bug' ? 'bug' : 'task',
    title: r.title.trim(),
    description: r.description ?? null,
    priority: r.priority ?? null,
    story_point: r.story_point,
    extras: r.type === 'bug' ? (r.extras ?? null) : null,
  }))
  creating.value = true
  try {
    await batchCreateWorkItems(props.storyId, items)
    toast.success(`已创建 ${items.length} 个子任务`)
    emit('created')
    onClose()
  } finally {
    creating.value = false
  }
}

function onClose() {
  abortCtrl?.abort()
  abortCtrl = null
  emit('update:open', false)
}

/** 关闭即重置，下次打开是干净面板 */
watch(
  () => props.open,
  (v) => {
    if (!v) {
      abortCtrl?.abort()
      abortCtrl = null
      loading.value = false
      rows.value = []
      hint.value = ''
    }
  },
)

/** 组件卸载（路由切走等）时中止在途 SSE，防连接泄漏 */
onUnmounted(() => {
  abortCtrl?.abort()
  abortCtrl = null
})
</script>

<template>
  <UiDialog
    :open="open"
    title="AI 拆解子任务"
    :width="680"
    top-level
    @update:open="(v: boolean) => (v ? emit('update:open', true) : onClose())"
  >
    <div class="space-y-3">
      <div class="text-sm text-[var(--color-text-muted)] truncate">
        拆解：<span class="font-medium text-[var(--color-text)]">{{ storyTitle }}</span>
      </div>
      <UiTextarea
        v-model="hint"
        :rows="2"
        placeholder="可选拆解提示，如「按前后端拆」「细化到接口级」「验证码问题单独列 bug」"
      />
      <UiButton variant="primary" size="sm" :loading="loading" @click="onBreakdown">
        <Sparkles :size="14" />
        {{ rows.length ? '重新拆解' : '开始拆解' }}
      </UiButton>

      <div v-if="rows.length" class="space-y-2 max-h-[46vh] overflow-auto pr-1">
        <div
          v-for="(r, i) in rows"
          :key="r.id"
          class="flex items-start gap-2 rounded-md border border-[var(--color-border)] p-2"
        >
          <input
            v-model="r.checked"
            type="checkbox"
            class="mt-2 shrink-0 cursor-pointer"
            :aria-label="`选中：${r.title || '未命名子任务'}`"
          />
          <div class="flex-1 min-w-0 space-y-1">
            <div class="flex items-center gap-2">
              <!-- UiSelect(SelectRoot) 无 DOM 根，class 透传不落地，外包一层定宽 -->
              <div class="w-24 shrink-0">
                <UiSelect v-model="r.type" :options="TYPE_OPTIONS" />
              </div>
              <UiInput v-model="r.title" placeholder="子任务标题" class="flex-1" />
              <span class="text-xs text-[var(--color-text-faint)] shrink-0">
                {{ r.priority ?? 'p2' }}{{ r.story_point ? ` · ${r.story_point}pt` : '' }}
                <template v-if="r.type === 'bug' && r.extras?.severity"> · {{ r.extras.severity }}</template>
              </span>
            </div>
            <div
              v-if="r.description"
              class="text-xs text-[var(--color-text-faint)] line-clamp-2 whitespace-pre-line"
            >
              {{ r.description }}
            </div>
          </div>
          <button
            type="button"
            class="mt-1.5 shrink-0 text-[var(--color-text-faint)] hover:text-red-500 cursor-pointer"
            :aria-label="`删除：${r.title || '未命名子任务'}`"
            @click="rows.splice(i, 1)"
          >
            <Trash2 :size="14" />
          </button>
        </div>
        <div
          v-if="loading"
          class="inline-flex items-center gap-1.5 text-xs text-[var(--color-text-muted)]"
        >
          <Loader2 :size="12" class="animate-spin" />还在拆…
        </div>
      </div>
      <div v-else-if="!loading" class="text-sm text-[var(--color-text-faint)]">
        点「开始拆解」让 AI 把这个需求拆成一条条 Task / Bug，逐条蹦出来后可勾选微调。
      </div>

      <div class="flex justify-end gap-2 pt-2 border-t border-[var(--color-border)]">
        <UiButton variant="secondary" size="sm" @click="onClose">取消</UiButton>
        <UiButton
          variant="primary"
          size="sm"
          :loading="creating"
          :disabled="pickedCount === 0"
          @click="onCreate"
        >
          批量创建 {{ pickedCount }} 条
        </UiButton>
      </div>
    </div>
  </UiDialog>
</template>
