import { reactive } from 'vue'

export interface PromptOptions {
  title?: string
  message?: string
  defaultValue?: string
  placeholder?: string
  confirmText?: string
  cancelText?: string
}

interface PromptState extends PromptOptions {
  open: boolean
  value: string
  resolver: ((v: string | null) => void) | null
}

const state = reactive<PromptState>({
  open: false,
  value: '',
  defaultValue: '',
  placeholder: '',
  confirmText: '确定',
  cancelText: '取消',
  resolver: null,
})

export function promptDialog(opts: PromptOptions): Promise<string | null> {
  return new Promise((resolve) => {
    state.title = opts.title ?? '请输入'
    state.message = opts.message
    state.defaultValue = opts.defaultValue ?? ''
    state.placeholder = opts.placeholder ?? ''
    state.confirmText = opts.confirmText ?? '确定'
    state.cancelText = opts.cancelText ?? '取消'
    state.value = opts.defaultValue ?? ''
    state.resolver = resolve
    state.open = true
  })
}

export function _promptState() {
  return state
}

export function _promptResolve(v: string | null) {
  state.open = false
  if (state.resolver) {
    state.resolver(v)
    state.resolver = null
  }
}
