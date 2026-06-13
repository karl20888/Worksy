<script setup lang="ts">
import { nextTick, ref, watch } from 'vue'
import { _promptState, _promptResolve } from './prompt'
import UiButton from './Button.vue'
import UiDialog from './Dialog.vue'
import UiInput from './Input.vue'

const state = _promptState()
const inputRef = ref<InstanceType<typeof UiInput> | null>(null)

watch(
  () => state.open,
  async (v) => {
    if (v) {
      await nextTick()
      const el = (inputRef.value as unknown as { $el?: HTMLElement } | null)?.$el
      const input = el?.querySelector('input') as HTMLInputElement | null
      input?.focus()
      input?.select()
    }
  },
)

function onConfirm() {
  _promptResolve(state.value)
}

function onEnterKey(e: KeyboardEvent) {
  if (e.key === 'Enter') {
    e.preventDefault()
    onConfirm()
  }
}
</script>

<template>
  <UiDialog
    :open="state.open"
    :width="420"
    :title="state.title || '请输入'"
    top-level
    @update:open="(v) => !v && _promptResolve(null)"
  >
    <div class="flex flex-col gap-2.5">
      <p v-if="state.message" class="text-sm text-[var(--color-text-muted)] m-0">
        {{ state.message }}
      </p>
      <UiInput
        ref="inputRef"
        v-model="state.value"
        :type="state.inputType || 'text'"
        :placeholder="state.placeholder"
        @keydown="onEnterKey"
      />
    </div>

    <template #footer>
      <UiButton variant="secondary" @click="_promptResolve(null)">{{ state.cancelText }}</UiButton>
      <UiButton variant="primary" @click="onConfirm">{{ state.confirmText }}</UiButton>
    </template>
  </UiDialog>
</template>
