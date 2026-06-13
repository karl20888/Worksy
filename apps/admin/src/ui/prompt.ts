import { reactive } from 'vue'

export interface PromptOptions {
  title?: string
  message?: string
  defaultValue?: string
  placeholder?: string
  confirmText?: string
  cancelText?: string
  /** 输入框类型：密码等敏感内容传 'password'，缺省 'text' */
  inputType?: 'text' | 'password'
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
  inputType: 'text',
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
    state.inputType = opts.inputType ?? 'text'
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
  state.value = '' // 敏感输入（如密码）不留在 reactive state 里
  if (state.resolver) {
    state.resolver(v)
    state.resolver = null
  }
}
