<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { toast, confirmDialog } from '@/ui'
import { Loader2, Plus, X } from 'lucide-vue-next'
import {
  addLink,
  deleteLink,
  KIND_LABEL,
  listLinks,
  OUTGOING_KIND_META,
  type LinkKind,
  type LinkKindOutgoing,
  type WorkItemLink,
} from '@/api/workItemLinks'
import { listWorkItems, STATUS_META, TYPE_META, type WorkItem } from '@/api/workItems'
import { useProjectStore } from '@/stores/project'
import { UiButton, UiSelect, type SelectOption } from '@/ui'

const props = defineProps<{
  workItemId: number
  workItemKey?: string
}>()

const project = useProjectStore()

const outgoing = ref<WorkItemLink[]>([])
const incoming = ref<WorkItemLink[]>([])
const loading = ref(false)

const adding = ref(false)
const newKind = ref<LinkKindOutgoing>('blocks')
const newToId = ref<number | null>(null)
const candidates = ref<WorkItem[]>([])
const candidatesLoading = ref(false)

async function refresh() {
  loading.value = true
  try {
    const data = await listLinks(props.workItemId)
    outgoing.value = data.outgoing
    incoming.value = data.incoming
  } finally {
    loading.value = false
  }
}

onMounted(refresh)
watch(() => props.workItemId, refresh)

async function loadCandidates(q?: string) {
  if (!project.current) return
  candidatesLoading.value = true
  try {
    const all = await listWorkItems(project.current.id, q ? { q } : {})
    const existingPeerIds = new Set([
      ...outgoing.value.map((l) => l.peer.id),
      ...incoming.value.map((l) => l.peer.id),
      props.workItemId,
    ])
    candidates.value = all.filter((w) => !existingPeerIds.has(w.id)).slice(0, 30)
  } finally {
    candidatesLoading.value = false
  }
}

let candTimer: ReturnType<typeof setTimeout> | null = null
const candQuery = ref('')
function onCandInput(e: Event) {
  candQuery.value = (e.target as HTMLInputElement).value
  if (candTimer) clearTimeout(candTimer)
  candTimer = setTimeout(() => loadCandidates(candQuery.value || undefined), 250)
}

function openAdd() {
  adding.value = true
  newKind.value = 'blocks'
  newToId.value = null
  candQuery.value = ''
  loadCandidates()
}
function cancelAdd() {
  adding.value = false
}

async function onConfirmAdd() {
  if (!newToId.value) return
  try {
    await addLink(props.workItemId, newToId.value, newKind.value)
    toast.success('已添加关联')
    adding.value = false
    await refresh()
  } catch {
    // 拦截器已弹错误
  }
}

async function onDelete(link: WorkItemLink, side: 'outgoing' | 'incoming') {
  const label = KIND_LABEL[link.kind as LinkKind] ?? link.kind
  if (!(await confirmDialog({ message: `确认移除「${label} ${link.peer.key}」？`, type: 'danger' }))) return
  await deleteLink(link.id)
  toast.success('已移除')
  if (side === 'outgoing') outgoing.value = outgoing.value.filter((l) => l.id !== link.id)
  else incoming.value = incoming.value.filter((l) => l.id !== link.id)
}

const total = computed(() => outgoing.value.length + incoming.value.length)

const KIND_OPTIONS: SelectOption[] = (['blocks', 'relates_to', 'parent_of', 'duplicates'] as LinkKindOutgoing[]).map(
  (k) => ({ value: k, label: `${OUTGOING_KIND_META[k].emoji} ${OUTGOING_KIND_META[k].label}` }),
)
</script>

<template>
  <div class="flex flex-col gap-2 pt-3 border-t border-[var(--color-border)] mt-3">
    <div class="flex items-center gap-2 font-semibold">
      <span class="text-sm text-[var(--color-text)]">🔗 关联工作项</span>
      <span class="text-xs px-2 py-px rounded-full bg-[var(--color-surface-soft)] text-[var(--color-text-faint)]">
        {{ total }}
      </span>
      <span class="flex-1" />
      <UiButton v-if="!adding" variant="outline" size="sm" @click="openAdd">
        <Plus :size="13" />
        添加关联
      </UiButton>
    </div>

    <!-- 添加面板 -->
    <div
      v-if="adding"
      class="flex items-center gap-2 p-2.5 rounded-lg border border-dashed border-[var(--color-border-strong)] bg-[var(--color-surface-soft)] flex-wrap"
    >
      <div class="w-[150px]">
        <UiSelect v-model="newKind" :options="KIND_OPTIONS" size="sm" />
      </div>
      <div class="flex-1 min-w-[220px] relative">
        <input
          :value="candQuery"
          placeholder="搜索同项目工作项 (key/标题)"
          class="w-full h-8 px-2.5 text-xs rounded-md bg-[var(--color-surface)] text-[var(--color-text)]
                 border border-[var(--color-border)] outline-none transition-colors
                 focus:border-[var(--color-primary)] focus:ring-2 focus:ring-[var(--color-primary)]/20"
          @input="onCandInput"
        />
        <div
          v-if="candidates.length > 0"
          class="absolute top-full left-0 right-0 mt-1 max-h-[220px] overflow-y-auto z-[20]
                 rounded-md border border-[var(--color-border)] bg-[var(--color-surface)] shadow-[var(--shadow)]"
        >
          <div
            v-if="candidatesLoading"
            class="inline-flex items-center gap-1.5 px-3 py-2 text-xs text-[var(--color-text-muted)]"
          >
            <Loader2 :size="12" class="animate-spin" />搜索中…
          </div>
          <button
            v-for="w in candidates"
            :key="w.id"
            type="button"
            class="flex items-center gap-2 w-full text-left px-2.5 py-1.5 text-[13px] cursor-pointer transition-colors"
            :class="newToId === w.id && 'bg-[var(--color-primary-soft)]'"
            @click="newToId = w.id"
          >
            <span class="font-mono text-[11px] text-[var(--color-text-faint)]">{{ w.key }}</span>
            <span
              class="px-1.5 py-px rounded text-[11px] font-semibold"
              :style="{ background: TYPE_META[w.type].color + '22', color: TYPE_META[w.type].color }"
            >
              {{ TYPE_META[w.type].label }}
            </span>
            <span class="text-[var(--color-text)] truncate flex-1">{{ w.title }}</span>
          </button>
        </div>
      </div>
      <UiButton variant="primary" size="sm" :disabled="!newToId" @click="onConfirmAdd">确定</UiButton>
      <UiButton variant="secondary" size="sm" @click="cancelAdd">取消</UiButton>
    </div>

    <!-- 空态 -->
    <div
      v-if="!loading && total === 0 && !adding"
      class="text-center py-4 text-[13px] text-[var(--color-text-faint)]"
    >
      🍃 还没有关联工作项，点上面"添加关联"把上下游连起来
    </div>

    <!-- outgoing 分组 -->
    <template v-for="kind in (['blocks', 'parent_of', 'relates_to', 'duplicates'] as LinkKind[])" :key="kind">
      <div v-if="outgoing.some((l) => l.kind === kind)" class="flex flex-col gap-1 mt-1">
        <div class="text-xs text-[var(--color-text-muted)] font-semibold py-0.5">{{ KIND_LABEL[kind] }}</div>
        <div
          v-for="l in outgoing.filter((x) => x.kind === kind)"
          :key="l.id"
          class="flex items-center gap-2 px-2.5 py-2 rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] text-[13px] hover:border-[var(--color-primary)]"
        >
          <span class="font-mono text-xs text-[var(--color-text-faint)]">{{ l.peer.key }}</span>
          <span
            class="px-1.5 py-px rounded text-[11px] font-semibold"
            :style="{ background: TYPE_META[l.peer.type].color + '22', color: TYPE_META[l.peer.type].color }"
          >
            {{ TYPE_META[l.peer.type].label }}
          </span>
          <span class="flex-1 truncate text-[var(--color-text)]">{{ l.peer.title }}</span>
          <span
            class="px-1.5 py-px rounded text-[11px] font-semibold"
            :style="{ background: STATUS_META[l.peer.status].color + '22', color: STATUS_META[l.peer.status].color }"
          >
            {{ STATUS_META[l.peer.status].label }}
          </span>
          <button
            type="button"
            class="px-1.5 py-0.5 rounded cursor-pointer text-[var(--color-text-faint)] hover:bg-[var(--color-danger-soft)] hover:text-[var(--color-danger)]"
            title="删除关联"
            @click="onDelete(l, 'outgoing')"
          >
            <X :size="12" />
          </button>
        </div>
      </div>
    </template>

    <!-- incoming 分组 -->
    <template v-for="kind in (['blocked_by', 'child_of', 'duplicated_by'] as LinkKind[])" :key="kind">
      <div v-if="incoming.some((l) => l.kind === kind)" class="flex flex-col gap-1 mt-1">
        <div class="text-xs text-[var(--color-text-muted)] font-semibold py-0.5">{{ KIND_LABEL[kind] }}</div>
        <div
          v-for="l in incoming.filter((x) => x.kind === kind)"
          :key="l.id"
          class="flex items-center gap-2 px-2.5 py-2 rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] text-[13px] hover:border-[var(--color-primary)]"
        >
          <span class="font-mono text-xs text-[var(--color-text-faint)]">{{ l.peer.key }}</span>
          <span
            class="px-1.5 py-px rounded text-[11px] font-semibold"
            :style="{ background: TYPE_META[l.peer.type].color + '22', color: TYPE_META[l.peer.type].color }"
          >
            {{ TYPE_META[l.peer.type].label }}
          </span>
          <span class="flex-1 truncate text-[var(--color-text)]">{{ l.peer.title }}</span>
          <span
            class="px-1.5 py-px rounded text-[11px] font-semibold"
            :style="{ background: STATUS_META[l.peer.status].color + '22', color: STATUS_META[l.peer.status].color }"
          >
            {{ STATUS_META[l.peer.status].label }}
          </span>
          <button
            type="button"
            class="px-1.5 py-0.5 rounded cursor-pointer text-[var(--color-text-faint)] hover:bg-[var(--color-danger-soft)] hover:text-[var(--color-danger)]"
            title="删除关联"
            @click="onDelete(l, 'incoming')"
          >
            <X :size="12" />
          </button>
        </div>
      </div>
    </template>
  </div>
</template>
