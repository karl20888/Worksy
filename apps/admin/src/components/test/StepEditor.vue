<script setup lang="ts">
import { Plus, X, ArrowUp, ArrowDown } from 'lucide-vue-next'
import { UiButton, UiInput } from '@/ui'
import type { TestStep } from '@/api/testCases'

const props = defineProps<{
  modelValue: TestStep[]
  readonly?: boolean
}>()
const emit = defineEmits<{
  (e: 'update:modelValue', v: TestStep[]): void
}>()

function emitUpdate(next: TestStep[]) {
  emit('update:modelValue', next)
}

function addStep() {
  emitUpdate([...props.modelValue, { action: '', expected: '' }])
}

function removeStep(i: number) {
  emitUpdate(props.modelValue.filter((_, idx) => idx !== i))
}

function updateField(i: number, field: 'action' | 'expected', v: string) {
  const next = props.modelValue.map((s, idx) => idx === i ? { ...s, [field]: v } : s)
  emitUpdate(next)
}

function moveUp(i: number) {
  if (i === 0) return
  const next = [...props.modelValue]
  ;[next[i - 1], next[i]] = [next[i], next[i - 1]]
  emitUpdate(next)
}

function moveDown(i: number) {
  if (i === props.modelValue.length - 1) return
  const next = [...props.modelValue]
  ;[next[i + 1], next[i]] = [next[i], next[i + 1]]
  emitUpdate(next)
}
</script>

<template>
  <div class="space-y-2">
    <div class="grid grid-cols-[2.5rem_1fr_1fr_2rem] gap-2 text-xs font-medium text-[var(--color-text-muted)] pb-1">
      <span>#</span>
      <span>步骤</span>
      <span>预期结果</span>
      <span></span>
    </div>

    <div
      v-for="(step, i) in modelValue"
      :key="i"
      class="grid grid-cols-[2.5rem_1fr_1fr_2rem] gap-2 items-start"
    >
      <!-- 序号 + 上下移动 -->
      <div class="flex flex-col items-center pt-1.5 text-[var(--color-text-faint)] text-xs">
        <span class="font-mono">{{ i + 1 }}</span>
        <template v-if="!readonly">
          <button
            type="button"
            class="hover:text-[var(--color-text)] disabled:opacity-30 disabled:cursor-not-allowed"
            :disabled="i === 0"
            @click="moveUp(i)"
            :title="`上移第 ${i + 1} 步`"
          >
            <ArrowUp :size="12" />
          </button>
          <button
            type="button"
            class="hover:text-[var(--color-text)] disabled:opacity-30 disabled:cursor-not-allowed"
            :disabled="i === modelValue.length - 1"
            @click="moveDown(i)"
            :title="`下移第 ${i + 1} 步`"
          >
            <ArrowDown :size="12" />
          </button>
        </template>
      </div>

      <!-- action -->
      <UiInput
        :model-value="step.action"
        @update:model-value="(v) => updateField(i, 'action', String(v))"
        :disabled="readonly"
        placeholder="操作描述"
      />

      <!-- expected -->
      <UiInput
        :model-value="step.expected"
        @update:model-value="(v) => updateField(i, 'expected', String(v))"
        :disabled="readonly"
        placeholder="预期结果"
      />

      <!-- 删除按钮 -->
      <button
        v-if="!readonly"
        type="button"
        class="pt-2 text-[var(--color-text-faint)] hover:text-[var(--color-danger)]"
        @click="removeStep(i)"
        :title="`删除第 ${i + 1} 步`"
      >
        <X :size="14" />
      </button>
    </div>

    <div v-if="!readonly" class="pt-1">
      <UiButton variant="ghost" size="sm" @click="addStep">
        <Plus :size="14" /> 添加步骤
      </UiButton>
    </div>

    <div v-if="modelValue.length === 0 && readonly" class="text-sm text-[var(--color-text-faint)]">
      无步骤
    </div>
  </div>
</template>
