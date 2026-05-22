import { reactive } from 'vue'

export type ToastType = 'success' | 'error' | 'warning' | 'info'

export interface ToastItem {
  id: number
  type: ToastType
  message: string
  duration: number
}

const state = reactive({
  items: [] as ToastItem[],
})

let seq = 1

function push(type: ToastType, message: string, duration = 2400): number {
  const id = seq++
  state.items.push({ id, type, message, duration })
  if (duration > 0) {
    setTimeout(() => dismiss(id), duration)
  }
  return id
}

export function dismiss(id: number) {
  const idx = state.items.findIndex((t) => t.id === id)
  if (idx >= 0) state.items.splice(idx, 1)
}

export const toast = {
  success: (m: string, d?: number) => push('success', m, d),
  error:   (m: string, d?: number) => push('error',   m, d),
  warning: (m: string, d?: number) => push('warning', m, d),
  info:    (m: string, d?: number) => push('info',    m, d),
}

export function useToast() {
  return toast
}

export function _toastState() {
  return state
}
