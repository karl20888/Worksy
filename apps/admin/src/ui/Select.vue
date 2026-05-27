<script setup lang="ts">
import { computed } from 'vue'
import {
  SelectRoot,
  SelectTrigger,
  SelectValue,
  SelectPortal,
  SelectContent,
  SelectViewport,
  SelectItem,
  SelectItemIndicator,
  SelectItemText,
  SelectIcon,
} from 'reka-ui'
import { Check, ChevronDown } from 'lucide-vue-next'
import { cn } from './cn'

export interface SelectOption {
  label: string
  value: string | number
}

const props = withDefaults(
  defineProps<{
    modelValue?: string | number | null
    options: SelectOption[]
    placeholder?: string
    size?: 'sm' | 'md' | 'lg'
    disabled?: boolean
    clearable?: boolean
  }>(),
  { size: 'md' },
)

const emit = defineEmits<{
  (e: 'update:modelValue', v: string | number | null): void
}>()

// reka-ui Select 接受 string；我们做内部转换
const internalValue = computed({
  get: () => (props.modelValue == null ? '' : String(props.modelValue)),
  set: (v: string) => {
    if (v === '' || v === '__clear__') {
      emit('update:modelValue', null)
      return
    }
    const orig = props.options.find((o) => String(o.value) === v)
    emit('update:modelValue', orig ? orig.value : v)
  },
})

const triggerClass = computed(() =>
  cn(
    'inline-flex w-full items-center justify-between gap-2 rounded-md border transition-all outline-none cursor-pointer',
    'bg-[var(--color-surface-soft)] text-[var(--color-text)] border-[var(--color-border)]',
    'hover:border-[var(--color-border-strong)]',
    'focus:bg-[var(--color-surface)] focus:border-[var(--color-primary)] focus:ring-2 focus:ring-[var(--color-primary)]/20',
    'data-[disabled]:opacity-60 data-[disabled]:cursor-not-allowed',
    'data-[placeholder]:text-[var(--color-text-faint)]',
    {
      sm: 'h-8 px-2.5 text-xs',
      md: 'h-9 px-3 text-sm',
      lg: 'h-11 px-4 text-base',
    }[props.size],
  ),
)

// 历史兼容：项目里有不少 options 第一项写成 { value: '', label: '全部 / (未指定) / ...' }
// 但 reka-ui 的 SelectItem 不允许 value=''（空串保留给"清除选中显示 placeholder"）。
// 这里自动把这种"伪 placeholder 项"剥离：从渲染中过滤，并在调用方没传 placeholder 时拿它的 label 顶上。
const placeholderOption = computed(() =>
  props.options.find((o) => o.value === '' || o.value == null),
)
const safeOptions = computed(() =>
  props.options.filter((o) => o.value !== '' && o.value != null),
)
const effectivePlaceholder = computed(() => props.placeholder ?? placeholderOption.value?.label ?? '请选择')

const currentLabel = computed(() => {
  const found = safeOptions.value.find((o) => String(o.value) === internalValue.value)
  return found ? found.label : ''
})
</script>

<template>
  <SelectRoot v-model="internalValue" :disabled="disabled">
    <SelectTrigger :class="triggerClass" :aria-label="effectivePlaceholder">
      <SelectValue
        :placeholder="effectivePlaceholder"
        class="flex-1 min-w-0 truncate text-left"
      >
        {{ currentLabel || effectivePlaceholder }}
      </SelectValue>
      <SelectIcon>
        <ChevronDown :size="14" class="text-[var(--color-text-muted)] shrink-0" />
      </SelectIcon>
    </SelectTrigger>

    <SelectPortal>
      <SelectContent
        position="popper"
        :side-offset="4"
        class="z-[3000] min-w-[var(--reka-select-trigger-width)] max-h-72 overflow-hidden rounded-md border border-[var(--color-border)] bg-[var(--color-surface)] shadow-[var(--shadow-lg)] py-1"
      >
        <SelectViewport class="p-1">
          <SelectItem
            v-if="clearable"
            value="__clear__"
            class="relative flex items-center cursor-pointer select-none px-2 py-1.5 rounded-md text-sm text-[var(--color-text-faint)] data-[highlighted]:bg-[var(--color-surface-soft)] outline-none"
          >
            <SelectItemText>清除选择</SelectItemText>
          </SelectItem>
          <SelectItem
            v-for="opt in safeOptions"
            :key="String(opt.value)"
            :value="String(opt.value)"
            class="relative flex items-center cursor-pointer select-none pl-7 pr-2 py-1.5 rounded-md text-sm text-[var(--color-text)] data-[highlighted]:bg-[var(--color-primary-soft)] data-[highlighted]:text-[var(--color-primary)] data-[state=checked]:font-semibold outline-none"
          >
            <SelectItemIndicator class="absolute left-2 inline-flex items-center justify-center">
              <Check :size="12" />
            </SelectItemIndicator>
            <SelectItemText>{{ opt.label }}</SelectItemText>
          </SelectItem>
        </SelectViewport>
      </SelectContent>
    </SelectPortal>
  </SelectRoot>
</template>
