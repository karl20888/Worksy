<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { toast } from '@/ui'
import { Loader2, Plus, X } from 'lucide-vue-next'
import { useProjectStore } from '@/stores/project'
import { updateProject, type WipLimits } from '@/api/projects'
import { UiButton, UiInput } from '@/ui'

const store = useProjectStore()
const saving = ref(false)

const dodItems = ref<string[]>([])
const wipLimits = ref<WipLimits>({})

const COLUMNS: Array<{ key: keyof WipLimits; label: string }> = [
  { key: 'backlog',   label: '待办（Backlog）' },
  { key: 'doing',     label: '进行中（Doing）' },
  { key: 'reviewing', label: '待评审（Reviewing）' },
  { key: 'done',      label: '已完成（Done）' },
]

function hydrate() {
  const p = store.current
  if (!p) return
  dodItems.value = [...(p.dod_template ?? [])]
  wipLimits.value = { ...(p.wip_limits ?? {}) }
}

onMounted(hydrate)
watch(() => store.current?.id, hydrate)

function addDodItem() {
  dodItems.value.push('')
}
function removeDodItem(i: number) {
  dodItems.value.splice(i, 1)
}

function applyDefaultDod() {
  dodItems.value = [
    '代码已合并到主干',
    '单元测试覆盖率 ≥ 80%',
    'Code Review 至少一人 Approve',
    '在测试环境部署并通过冒烟测试',
    'PO 在 Sprint Review 已点头验收',
    '相关接口文档已更新',
  ]
}

async function save() {
  if (!store.current) return
  saving.value = true
  try {
    const cleanedDod = dodItems.value.map((s) => s.trim()).filter(Boolean)
    const cleanedWip: WipLimits = {}
    for (const { key } of COLUMNS) {
      const v = wipLimits.value[key]
      if (v != null && v > 0) cleanedWip[key] = v
    }
    const updated = await updateProject(store.current.id, {
      dod_template: cleanedDod,
      wip_limits: cleanedWip,
    })
    // 让 store 拿到最新设置
    store.current.dod_template = updated.dod_template
    store.current.wip_limits = updated.wip_limits
    toast.success('项目设置已保存')
  } finally {
    saving.value = false
  }
}

const canManage = computed(() => store.canManage)
</script>

<template>
  <div class="flex flex-col gap-5 max-w-[820px]">
    <div
      v-if="!store.current"
      class="inline-flex items-center gap-1.5 text-sm text-[var(--color-text-muted)]"
    >
      <Loader2 :size="14" class="animate-spin" />
      加载中…
    </div>

    <template v-else>
      <div class="flex justify-between items-end">
        <div>
          <h3 class="m-0 text-lg font-bold text-[var(--color-text)]">项目设置</h3>
          <p class="m-0 text-[13px] text-[var(--color-text-muted)] mt-1">
            敏捷流程相关的项目级配置。仅 Owner / PM 可编辑。
          </p>
        </div>
        <UiButton
          v-if="canManage"
          variant="primary"
          :loading="saving"
          @click="save"
        >
          保存设置
        </UiButton>
      </div>

      <!-- WIP 限制 -->
      <section class="rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] p-5">
        <div class="flex items-baseline gap-2 mb-3">
          <h4 class="m-0 text-base font-semibold text-[var(--color-text)]">看板 WIP 限制</h4>
          <span class="text-[12px] text-[var(--color-text-muted)]">
            每列最多允许的工作项数，超限不会阻断但会标红提示。留空 = 不限。
          </span>
        </div>
        <div class="grid grid-cols-4 gap-3">
          <div v-for="col in COLUMNS" :key="col.key">
            <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
              {{ col.label }}
            </label>
            <UiInput
              :model-value="wipLimits[col.key] == null ? '' : String(wipLimits[col.key])"
              type="number"
              :disabled="!canManage"
              placeholder="不限"
              @update:model-value="(v: string) => {
                if (v === '' || Number.isNaN(Number(v))) delete wipLimits[col.key]
                else wipLimits[col.key] = Number(v)
              }"
            />
          </div>
        </div>
        <p class="mt-3 text-[12px] text-[var(--color-text-faint)]">
          常用经验值：Doing 列 = 团队人数 × 1.5；Reviewing 列 = 团队人数 × 0.8。
        </p>
      </section>

      <!-- DoD 模板 -->
      <section class="rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] p-5">
        <div class="flex items-baseline justify-between gap-2 mb-3">
          <div>
            <h4 class="m-0 text-base font-semibold text-[var(--color-text)]">
              DoD 默认模板（Definition of Done）
            </h4>
            <p class="m-0 text-[12px] text-[var(--color-text-muted)] mt-1">
              新建工作项时会自动复制这些检查项。状态拖到「已完成」前会校验是否全部勾选。
            </p>
          </div>
          <button
            v-if="canManage"
            type="button"
            class="text-[12px] text-[var(--color-primary)] hover:underline cursor-pointer"
            @click="applyDefaultDod"
          >
            填充推荐模板
          </button>
        </div>

        <div v-if="dodItems.length === 0" class="text-sm text-[var(--color-text-faint)] py-3">
          还没有任何 DoD 检查项。
        </div>
        <div v-else class="flex flex-col gap-2">
          <div
            v-for="(_, i) in dodItems"
            :key="i"
            class="flex items-center gap-2"
          >
            <span class="text-[11px] text-[var(--color-text-faint)] w-5 text-right">{{ i + 1 }}.</span>
            <UiInput
              v-model="dodItems[i]"
              :disabled="!canManage"
              placeholder="例如：代码已合并到主干"
            />
            <button
              v-if="canManage"
              type="button"
              class="w-8 h-8 inline-flex items-center justify-center rounded-md text-[var(--color-text-muted)] hover:bg-[var(--color-danger-soft)] hover:text-[var(--color-danger)] cursor-pointer"
              title="移除此项"
              @click="removeDodItem(i)"
            >
              <X :size="14" />
            </button>
          </div>
        </div>

        <UiButton
          v-if="canManage"
          variant="secondary"
          class="mt-3"
          @click="addDodItem"
        >
          <Plus :size="14" />
          添加检查项
        </UiButton>
      </section>
    </template>
  </div>
</template>
