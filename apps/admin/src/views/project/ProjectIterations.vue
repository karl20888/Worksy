<script setup lang="ts">
import { computed, reactive, ref } from 'vue'
import { toast, confirmDialog } from '@/ui'
import { Plus } from 'lucide-vue-next'
import { useProjectStore } from '@/stores/project'
import {
  closeIteration,
  createIteration,
  deleteIteration,
  startIteration,
  updateIteration,
  type Iteration,
  type IterationStatus,
} from '@/api/iterations'
import EmptyArt from '@/components/EmptyArt.vue'
import {
  UiBadge,
  UiButton,
  UiDialog,
  UiInput,
  UiSelect,
  UiTextarea,
  type SelectOption,
} from '@/ui'
import { useFormValidation } from '@/composables/useFormValidation'

const store = useProjectStore()
const dialogOpen = ref(false)
const submitting = ref(false)
const editingId = ref<number | null>(null)

const form = reactive({
  name: '',
  goal: '',
  start_date: '',
  end_date: '',
  status: 'planned' as IterationStatus,
})

const { errors, validateField, validateAll } = useFormValidation(form, {
  name(v) {
    if (!(v as string).trim()) return '请输入迭代名称'
    return ''
  },
  start_date(v) {
    if (!(v as string)) return '请选择开始日期'
    return ''
  },
  end_date(v) {
    if (!(v as string)) return '请选择结束日期'
    return ''
  },
})

function openCreate() {
  editingId.value = null
  form.name = ''
  form.goal = ''
  form.start_date = ''
  form.end_date = ''
  form.status = 'planned'
  errors.name = ''
  errors.start_date = ''
  errors.end_date = ''
  dialogOpen.value = true
}

function openEdit(it: Iteration) {
  editingId.value = it.id
  form.name = it.name
  form.goal = it.goal ?? ''
  form.start_date = it.start_date
  form.end_date = it.end_date
  form.status = it.status
  errors.name = ''
  errors.start_date = ''
  errors.end_date = ''
  dialogOpen.value = true
}

async function onSubmit() {
  if (!validateAll() || !store.current) return
  submitting.value = true
  try {
    if (editingId.value == null) {
      await createIteration(store.current.id, {
        name: form.name,
        goal: form.goal || undefined,
        start_date: form.start_date,
        end_date: form.end_date,
      })
      toast.success('迭代已创建')
    } else {
      await updateIteration(editingId.value, {
        name: form.name,
        goal: form.goal || undefined,
        start_date: form.start_date,
        end_date: form.end_date,
        status: form.status,
      })
      toast.success('已保存')
    }
    dialogOpen.value = false
    await store.reloadIterations()
  } finally {
    submitting.value = false
  }
}

async function onDelete(it: Iteration) {
  if (!(await confirmDialog({ message: `确认删除迭代「${it.name}」？`, type: 'danger' }))) return
  await deleteIteration(it.id)
  toast.success('已删除')
  await store.reloadIterations()
}

async function onStart(it: Iteration) {
  const ok = await confirmDialog({
    message: `开始迭代「${it.name}」？\n承诺点数会被锁定（用于 Velocity 趋势）。`,
    type: 'info',
  })
  if (!ok) return
  try {
    await startIteration(it.id)
    toast.success(`迭代「${it.name}」已开始 🚀`)
    await store.reloadIterations()
  } catch (e) {
    console.error(e)
  }
}

async function onClose(it: Iteration) {
  const unfinished = it.stats.total_count - it.stats.done_count
  const ok = await confirmDialog({
    message:
      unfinished > 0
        ? `关闭迭代「${it.name}」？\n仍有 ${unfinished} 项未完成（请考虑回归 Backlog 或顺延）。`
        : `关闭迭代「${it.name}」？所有工作项已完成 🎉`,
    type: unfinished > 0 ? 'warning' : 'info',
  })
  if (!ok) return
  try {
    const resp = await closeIteration(it.id)
    if (resp.unfinished_count > 0) {
      toast.warning(`迭代已关闭，${resp.unfinished_count} 项未完成请回归 Backlog`)
    } else {
      toast.success(`迭代「${it.name}」已关闭 🏁`)
    }
    await store.reloadIterations()
  } catch (e) {
    console.error(e)
  }
}

const STATUS_LABEL: Record<IterationStatus, { label: string; variant: 'default' | 'primary' | 'success' }> = {
  planned: { label: '规划中', variant: 'default' },
  active:  { label: '进行中', variant: 'primary' },
  closed:  { label: '已完结', variant: 'success' },
}

const STATUS_OPTIONS: SelectOption[] = [
  { value: 'planned', label: '规划中' },
  { value: 'active',  label: '进行中' },
  { value: 'closed',  label: '已完结' },
]

const dialogTitle = computed(() => (editingId.value == null ? '新建迭代' : '编辑迭代'))
</script>

<template>
  <div class="h-full flex flex-col gap-3">
    <div class="shrink-0 flex justify-between items-center">
      <h3 class="m-0 text-lg font-bold text-[var(--color-text)]">迭代</h3>
      <UiButton v-if="store.canManage" variant="primary" @click="openCreate">
        <Plus :size="14" />
        新建迭代
      </UiButton>
    </div>

    <div class="flex-1 min-h-0 overflow-auto">
      <EmptyArt v-if="store.iterations.length === 0" type="box" title="还没有迭代" />

      <div
        v-else
        class="rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)]"
      >
        <table class="w-full text-sm border-collapse">
          <thead class="bg-[var(--color-surface-soft)] sticky top-0 z-10">
          <tr class="text-left text-[12px] font-semibold text-[var(--color-text-muted)]">
            <th class="px-3 py-2.5">名称</th>
            <th class="px-3 py-2.5">目标</th>
            <th class="px-3 py-2.5 w-[110px]">起止</th>
            <th class="px-3 py-2.5 w-[200px]">完成度</th>
            <th class="px-3 py-2.5 w-[100px]">状态</th>
            <th class="px-3 py-2.5 w-[240px] text-right">操作</th>
          </tr>
        </thead>
        <tbody>
          <tr
            v-for="row in store.iterations"
            :key="row.id"
            class="border-t border-[var(--color-border)] transition-colors hover:bg-[var(--color-surface-soft)]"
          >
            <td class="px-3 py-2.5 font-semibold text-[var(--color-text)]">{{ row.name }}</td>
            <td class="px-3 py-2.5 text-[var(--color-text-muted)]">{{ row.goal || '—' }}</td>
            <td class="px-3 py-2.5 text-[var(--color-text)] text-[12px]">
              <div>{{ row.start_date }}</div>
              <div class="text-[var(--color-text-muted)]">→ {{ row.end_date }}</div>
            </td>
            <td class="px-3 py-2.5">
              <div class="flex flex-col gap-1">
                <div class="flex items-center gap-2 text-[12px] text-[var(--color-text-muted)]">
                  <span>{{ row.stats.done_count }}/{{ row.stats.total_count }} 项</span>
                  <span v-if="row.stats.total_points > 0">
                    · {{ row.stats.done_points }}/{{ row.stats.total_points }} pt
                  </span>
                  <span
                    v-if="row.committed_points_snapshot != null"
                    class="text-[var(--color-text-faint)]"
                    :title="`承诺 ${row.committed_points_snapshot} 点`"
                  >
                    （承诺 {{ row.committed_points_snapshot }}）
                  </span>
                </div>
                <div class="h-1.5 rounded-full bg-[var(--color-border)] overflow-hidden">
                  <div
                    class="h-full bg-[var(--color-primary)] transition-all"
                    :style="{ width: `${Math.min(100, Math.round(row.stats.progress))}%` }"
                  />
                </div>
              </div>
            </td>
            <td class="px-3 py-2.5">
              <UiBadge :variant="STATUS_LABEL[row.status as IterationStatus].variant">
                {{ STATUS_LABEL[row.status as IterationStatus].label }}
              </UiBadge>
            </td>
            <td class="px-3 py-2.5 text-right space-x-3 text-[13px]">
              <button
                v-if="store.canManage && row.status === 'planned'"
                type="button"
                class="text-[var(--color-primary)] hover:underline cursor-pointer font-medium"
                title="开始迭代（锁定承诺点数）"
                @click="onStart(row)"
              >
                🚀 开始
              </button>
              <button
                v-if="store.canManage && row.status === 'active'"
                type="button"
                class="text-[var(--color-success)] hover:underline cursor-pointer font-medium"
                title="关闭迭代"
                @click="onClose(row)"
              >
                🏁 关闭
              </button>
              <button
                v-if="store.canManage"
                type="button"
                class="text-[var(--color-primary)] hover:underline cursor-pointer"
                @click="openEdit(row)"
              >
                编辑
              </button>
              <button
                v-if="store.canManage"
                type="button"
                class="text-[var(--color-danger)] hover:underline cursor-pointer"
                @click="onDelete(row)"
              >
                删除
              </button>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    </div>

    <UiDialog v-model:open="dialogOpen" :title="dialogTitle" :width="500">
      <form class="flex flex-col gap-4" @submit.prevent="onSubmit">
        <div>
          <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
            名称 <span class="text-[var(--color-danger)]">*</span>
          </label>
          <UiInput
            v-model="form.name"
            placeholder="Sprint-1 / Q1-第一轮 ..."
            :error="!!errors.name"
            @blur="validateField('name')"
            @input="errors.name = ''"
          />
          <p v-if="errors.name" class="text-xs text-[var(--color-danger)] mt-1">{{ errors.name }}</p>
        </div>
        <div>
          <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">目标（可选）</label>
          <UiTextarea v-model="form.goal" :rows="2" maxlength="500" />
        </div>
        <div class="grid grid-cols-2 gap-3">
          <div>
            <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
              开始日期 <span class="text-[var(--color-danger)]">*</span>
            </label>
            <UiInput v-model="form.start_date" type="date" :error="!!errors.start_date"
              @blur="validateField('start_date')"
              @input="errors.start_date = ''" />
            <p v-if="errors.start_date" class="text-xs text-[var(--color-danger)] mt-1">{{ errors.start_date }}</p>
          </div>
          <div>
            <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
              结束日期 <span class="text-[var(--color-danger)]">*</span>
            </label>
            <UiInput v-model="form.end_date" type="date" :error="!!errors.end_date"
              @blur="validateField('end_date')"
              @input="errors.end_date = ''" />
            <p v-if="errors.end_date" class="text-xs text-[var(--color-danger)] mt-1">{{ errors.end_date }}</p>
          </div>
        </div>
        <div v-if="editingId != null">
          <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">状态</label>
          <UiSelect v-model="form.status" :options="STATUS_OPTIONS" />
        </div>
      </form>
      <template #footer>
        <UiButton variant="secondary" @click="dialogOpen = false">取消</UiButton>
        <UiButton variant="primary" :loading="submitting" @click="onSubmit">
          {{ editingId == null ? '创建' : '保存' }}
        </UiButton>
      </template>
    </UiDialog>
  </div>
</template>
