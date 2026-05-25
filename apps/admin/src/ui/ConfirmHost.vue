<script setup lang="ts">
import { computed } from 'vue'
import { AlertCircle, AlertTriangle, Info } from 'lucide-vue-next'
import UiDialog from './Dialog.vue'
import UiButton from './Button.vue'
import { _confirmResolve, _confirmState } from './confirm'

const state = _confirmState()

const meta = computed(() => {
  if (state.type === 'danger') {
    return { icon: AlertCircle, color: 'var(--color-danger)', variant: 'danger' as const }
  }
  if (state.type === 'warning') {
    return { icon: AlertTriangle, color: 'var(--color-warning)', variant: 'primary' as const }
  }
  return { icon: Info, color: 'var(--color-primary)', variant: 'primary' as const }
})

function onUpdateOpen(v: boolean) {
  if (!v) _confirmResolve(false)
}
</script>

<template>
  <UiDialog
    :open="state.open"
    :title="state.title ?? '提示'"
    :width="420"
    top-level
    @update:open="onUpdateOpen"
  >
    <div class="flex items-start gap-3">
      <component :is="meta.icon" :size="22" :style="{ color: meta.color }" class="shrink-0 mt-0.5" />
      <div class="flex-1 text-sm text-[var(--color-text)] whitespace-pre-wrap break-words">
        {{ state.message }}
      </div>
    </div>
    <template #footer>
      <UiButton variant="secondary" @click="_confirmResolve(false)">{{ state.cancelText }}</UiButton>
      <UiButton :variant="meta.variant" @click="_confirmResolve(true)">{{ state.confirmText }}</UiButton>
    </template>
  </UiDialog>
</template>
