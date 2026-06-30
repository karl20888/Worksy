import { reactive, ref } from 'vue'

type FieldRule<T = Record<string, unknown>> = (value: unknown, form: T) => string // 返回 '' 表示通过

export interface FieldRules<T = Record<string, unknown>> {
  [field: string]: FieldRule<T>
}

/**
 * 通用表单验证 composable
 * - validateField(field): 失焦时校验单个字段
 * - validateAll(): 提交时校验所有字段
 * - errors: 响应式错误对象 { fieldName: message }
 * - reset(): 清空所有错误
 *
 * 用法：
 *   const { errors, validateField, validateAll } = useFormValidation(form, {
 *     username: (v) => !v ? '请输入用户名' : '',
 *     email:    (v) => !/^...$/.test(v) ? '邮箱格式不正确' : '',
 *   })
 *
 * 模板中：
 *   <input @blur="validateField('username')" @input="errors.username = ''" />
 *   <p v-if="errors.username">{{ errors.username }}</p>
 */
export function useFormValidation<T extends Record<string, unknown>>(
  form: T,
  rules: FieldRules<T>,
) {
  const errors = reactive<Record<string, string>>({})
  const fieldValid = reactive<Record<string, boolean>>({})

  /** 校验单个字段，清除并重新设置该字段的错误 */
  function validateField(field: string): boolean {
    const rule = rules[field]
    if (!rule) {
      errors[field] = ''
      fieldValid[field] = true
      return true
    }
    const msg = rule(form[field], form)
    errors[field] = msg
    fieldValid[field] = !msg
    return !msg
  }

  /** 校验所有字段，返回是否全部通过 */
  function validateAll(): boolean {
    let ok = true
    for (const field of Object.keys(rules)) {
      if (!validateField(field)) ok = false
    }
    return ok
  }

  /** 清空所有校验状态 */
  function reset() {
    for (const key of Object.keys(errors)) {
      errors[key] = ''
    }
    for (const key of Object.keys(fieldValid)) {
      fieldValid[key] = true
    }
  }

  return { errors, fieldValid, validateField, validateAll, reset }
}
