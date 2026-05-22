import { reactive } from 'vue'

export interface ConfirmOptions {
  title?: string
  message: string
  type?: 'info' | 'warning' | 'danger'
  confirmText?: string
  cancelText?: string
}

interface ConfirmState extends ConfirmOptions {
  open: boolean
  resolver: ((v: boolean) => void) | null
}

const state = reactive<ConfirmState>({
  open: false,
  message: '',
  type: 'warning',
  confirmText: '确定',
  cancelText: '取消',
  resolver: null,
})

export function confirmDialog(opts: ConfirmOptions): Promise<boolean> {
  return new Promise((resolve) => {
    state.title = opts.title
    state.message = opts.message
    state.type = opts.type ?? 'warning'
    state.confirmText = opts.confirmText ?? '确定'
    state.cancelText = opts.cancelText ?? '取消'
    state.resolver = resolve
    state.open = true
  })
}

export function _confirmState() {
  return state
}

export function _confirmResolve(v: boolean) {
  state.open = false
  if (state.resolver) {
    state.resolver(v)
    state.resolver = null
  }
}
