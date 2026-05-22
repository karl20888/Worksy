<script setup lang="ts">
import { AlertCircle, AlertTriangle, CheckCircle2, Info, X } from 'lucide-vue-next'
import { _toastState, dismiss, type ToastType } from './toast'

const state = _toastState()

const ICONS: Record<ToastType, typeof CheckCircle2> = {
  success: CheckCircle2,
  error:   AlertCircle,
  warning: AlertTriangle,
  info:    Info,
}

const COLORS: Record<ToastType, string> = {
  success: 'var(--color-success)',
  error:   'var(--color-danger)',
  warning: 'var(--color-warning)',
  info:    'var(--color-primary)',
}
</script>

<template>
  <Teleport to="body">
    <div class="fixed top-4 left-1/2 -translate-x-1/2 z-[9999] flex flex-col gap-2 pointer-events-none">
      <TransitionGroup name="toast">
        <div
          v-for="t in state.items"
          :key="t.id"
          class="pointer-events-auto min-w-[280px] max-w-[440px] flex items-start gap-2.5 px-4 py-3 rounded-lg border bg-[var(--color-surface)] shadow-[var(--shadow-lg)]"
          :style="{ borderColor: COLORS[t.type] + '66' }"
        >
          <component :is="ICONS[t.type]" :size="18" :style="{ color: COLORS[t.type] }" class="shrink-0 mt-0.5" />
          <div class="flex-1 text-sm text-[var(--color-text)] break-words">{{ t.message }}</div>
          <button
            type="button"
            class="shrink-0 inline-flex items-center justify-center w-5 h-5 rounded text-[var(--color-text-faint)] hover:bg-[var(--color-surface-soft)] hover:text-[var(--color-text)] cursor-pointer"
            @click="dismiss(t.id)"
          >
            <X :size="12" />
          </button>
        </div>
      </TransitionGroup>
    </div>
  </Teleport>
</template>

<style scoped>
.toast-enter-active, .toast-leave-active {
  transition: all 0.22s ease;
}
.toast-enter-from {
  opacity: 0;
  transform: translateY(-12px);
}
.toast-leave-to {
  opacity: 0;
  transform: translateY(-6px) scale(0.96);
}
.toast-leave-active {
  position: absolute;
  left: 0;
  right: 0;
}
</style>
