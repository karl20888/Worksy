<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import dayjs, { type Dayjs } from 'dayjs'
import { CalendarDays, ChevronLeft, ChevronRight, X } from 'lucide-vue-next'
import {
  PopoverRoot,
  PopoverTrigger,
  PopoverPortal,
  PopoverContent,
} from 'reka-ui'
import { cn } from './cn'

type DateStr = string

const props = withDefaults(
  defineProps<{
    start?: DateStr | null
    end?: DateStr | null
    placeholder?: [string, string]
    size?: 'sm' | 'md' | 'lg'
    disabled?: boolean
    clearable?: boolean
  }>(),
  {
    start: '',
    end: '',
    placeholder: () => ['开始日期', '截止日期'],
    size: 'md',
    clearable: true,
  },
)

const emit = defineEmits<{
  (e: 'update:start', v: DateStr): void
  (e: 'update:end', v: DateStr): void
}>()

const FMT = 'YYYY-MM-DD'
const DISPLAY = 'YYYY/MM/DD'

function toDay(s?: DateStr | null): Dayjs | null {
  if (!s) return null
  const d = dayjs(s)
  return d.isValid() ? d : null
}
function toStr(d: Dayjs | null): DateStr {
  return d ? d.format(FMT) : ''
}
function isSameDay(a: Dayjs | null, b: Dayjs | null): boolean {
  if (!a || !b) return false
  return a.isSame(b, 'day')
}
function inRange(d: Dayjs, a: Dayjs | null, b: Dayjs | null): boolean {
  if (!a || !b) return false
  const [lo, hi] = a.isBefore(b) ? [a, b] : [b, a]
  return (d.isAfter(lo, 'day') || d.isSame(lo, 'day')) && (d.isBefore(hi, 'day') || d.isSame(hi, 'day'))
}

const open = ref(false)
const startDay = computed(() => toDay(props.start))
const endDay = computed(() => toDay(props.end))

const viewMonth = ref<Dayjs>((startDay.value ?? dayjs()).startOf('month'))
watch(open, (v) => {
  if (v) {
    viewMonth.value = (startDay.value ?? dayjs()).startOf('month')
    pickingEnd.value = !!startDay.value && !endDay.value
    hoverDay.value = null
  }
})

const pickingEnd = ref(false)
const hoverDay = ref<Dayjs | null>(null)

const WEEKDAYS = ['一', '二', '三', '四', '五', '六', '日']

const cells = computed(() => {
  const first = viewMonth.value.startOf('month')
  const offset = (first.day() + 6) % 7
  const start = first.subtract(offset, 'day')
  return Array.from({ length: 42 }, (_, i) => start.add(i, 'day'))
})

const headingText = computed(() => viewMonth.value.format('YYYY 年 M 月'))

function prevMonth() { viewMonth.value = viewMonth.value.subtract(1, 'month') }
function nextMonth() { viewMonth.value = viewMonth.value.add(1, 'month') }
function prevYear() { viewMonth.value = viewMonth.value.subtract(1, 'year') }
function nextYear() { viewMonth.value = viewMonth.value.add(1, 'year') }

function pickCell(d: Dayjs) {
  if (!pickingEnd.value) {
    emit('update:start', toStr(d))
    emit('update:end', '')
    pickingEnd.value = true
    hoverDay.value = null
    return
  }
  const s = startDay.value
  if (s && d.isBefore(s, 'day')) {
    emit('update:start', toStr(d))
    emit('update:end', toStr(s))
  } else {
    emit('update:end', toStr(d))
  }
  pickingEnd.value = false
  hoverDay.value = null
  setTimeout(() => { open.value = false }, 120)
}

function cellClasses(d: Dayjs) {
  const today = dayjs()
  const isCur = d.month() === viewMonth.value.month()
  const isToday = isSameDay(d, today)
  const isStart = isSameDay(d, startDay.value)
  const isEnd = isSameDay(d, endDay.value)
  const previewEnd = pickingEnd.value ? hoverDay.value : null
  const isRange = inRange(d, startDay.value, endDay.value ?? previewEnd)
  const isRangeStart = isStart || (pickingEnd.value && previewEnd && startDay.value && previewEnd.isBefore(startDay.value, 'day') && isSameDay(d, previewEnd))
  const isRangeEnd = isEnd || (pickingEnd.value && previewEnd && startDay.value && previewEnd.isAfter(startDay.value, 'day') && isSameDay(d, previewEnd))
  return cn(
    'relative h-8 text-[13px] flex items-center justify-center cursor-pointer select-none transition-colors',
    !isCur && 'text-[var(--color-text-faint)]',
    isCur && !isRange && 'text-[var(--color-text)] hover:bg-[var(--color-surface-soft)]',
    isRange && !isRangeStart && !isRangeEnd && 'bg-[var(--color-primary-soft)] text-[var(--color-primary)]',
    (isRangeStart || isRangeEnd) && 'bg-[var(--color-primary)] text-white font-semibold rounded-md',
    isToday && !isRangeStart && !isRangeEnd && 'ring-1 ring-inset ring-[var(--color-primary)]/50 rounded-md',
  )
}

const displayStart = computed(() => (startDay.value ? startDay.value.format(DISPLAY) : ''))
const displayEnd = computed(() => (endDay.value ? endDay.value.format(DISPLAY) : ''))
const hasValue = computed(() => !!(startDay.value || endDay.value))

const sizeClass = computed(
  () =>
    ({
      sm: 'h-8 px-2.5 text-xs',
      md: 'h-9 px-3 text-sm',
      lg: 'h-11 px-4 text-base',
    })[props.size],
)

function onClear(e: Event) {
  e.stopPropagation()
  emit('update:start', '')
  emit('update:end', '')
  pickingEnd.value = false
}

function pickToday() {
  const t = dayjs().startOf('day')
  emit('update:start', toStr(t))
  emit('update:end', toStr(t))
  pickingEnd.value = false
  setTimeout(() => { open.value = false }, 120)
}

function pickThisWeek() {
  const now = dayjs()
  const monday = now.subtract((now.day() + 6) % 7, 'day').startOf('day')
  const sunday = monday.add(6, 'day')
  emit('update:start', toStr(monday))
  emit('update:end', toStr(sunday))
  pickingEnd.value = false
  setTimeout(() => { open.value = false }, 120)
}

function pickNext7() {
  const t = dayjs().startOf('day')
  emit('update:start', toStr(t))
  emit('update:end', toStr(t.add(6, 'day')))
  pickingEnd.value = false
  setTimeout(() => { open.value = false }, 120)
}
</script>

<template>
  <PopoverRoot v-model:open="open">
    <PopoverTrigger as-child>
      <button
        type="button"
        :disabled="disabled"
        :class="
          cn(
            'group w-full inline-flex items-center gap-2 bg-[var(--color-surface-soft)] text-left',
            'border border-[var(--color-border)] rounded-md transition-all outline-none',
            'hover:border-[var(--color-border-strong)]',
            'focus:bg-[var(--color-surface)] focus:border-[var(--color-primary)] focus:ring-2 focus:ring-[var(--color-primary)]/20',
            'disabled:opacity-60 disabled:cursor-not-allowed',
            sizeClass,
            open && '!bg-[var(--color-surface)] !border-[var(--color-primary)] ring-2 ring-[var(--color-primary)]/20',
          )
        "
      >
        <CalendarDays :size="14" class="shrink-0 text-[var(--color-text-faint)]" />
        <span
          class="flex-1 inline-flex items-center gap-1.5 min-w-0 truncate"
          :class="!hasValue && 'text-[var(--color-text-faint)]'"
        >
          <span :class="!displayStart && 'text-[var(--color-text-faint)]'">
            {{ displayStart || placeholder[0] }}
          </span>
          <span class="text-[var(--color-text-faint)]">→</span>
          <span :class="!displayEnd && 'text-[var(--color-text-faint)]'">
            {{ displayEnd || placeholder[1] }}
          </span>
        </span>
        <button
          v-if="clearable && hasValue && !disabled"
          type="button"
          class="shrink-0 inline-flex items-center justify-center w-4 h-4 rounded-full opacity-0 group-hover:opacity-100 transition-opacity text-[var(--color-text-faint)] hover:text-[var(--color-danger)] hover:bg-[var(--color-surface-soft)]"
          title="清空"
          @click="onClear"
        >
          <X :size="12" />
        </button>
      </button>
    </PopoverTrigger>

    <PopoverPortal>
      <PopoverContent
        :side-offset="6"
        align="start"
        class="z-50 rounded-lg p-3 bg-[var(--color-surface)] border border-[var(--color-border)] shadow-[var(--shadow-lg)] w-[300px]"
      >
        <!-- Header: 上一年/月  标题  下一月/年 -->
        <div class="flex items-center justify-between mb-2">
          <div class="flex items-center gap-0.5">
            <button
              type="button"
              class="w-7 h-7 inline-flex items-center justify-center rounded text-[var(--color-text-muted)] hover:bg-[var(--color-surface-soft)] hover:text-[var(--color-text)] transition-colors"
              title="上一年"
              @click="prevYear"
            >
              <ChevronLeft :size="14" />
              <ChevronLeft :size="14" class="-ml-2" />
            </button>
            <button
              type="button"
              class="w-7 h-7 inline-flex items-center justify-center rounded text-[var(--color-text-muted)] hover:bg-[var(--color-surface-soft)] hover:text-[var(--color-text)] transition-colors"
              title="上一月"
              @click="prevMonth"
            >
              <ChevronLeft :size="14" />
            </button>
          </div>

          <div class="text-sm font-semibold text-[var(--color-text)]">{{ headingText }}</div>

          <div class="flex items-center gap-0.5">
            <button
              type="button"
              class="w-7 h-7 inline-flex items-center justify-center rounded text-[var(--color-text-muted)] hover:bg-[var(--color-surface-soft)] hover:text-[var(--color-text)] transition-colors"
              title="下一月"
              @click="nextMonth"
            >
              <ChevronRight :size="14" />
            </button>
            <button
              type="button"
              class="w-7 h-7 inline-flex items-center justify-center rounded text-[var(--color-text-muted)] hover:bg-[var(--color-surface-soft)] hover:text-[var(--color-text)] transition-colors"
              title="下一年"
              @click="nextYear"
            >
              <ChevronRight :size="14" />
              <ChevronRight :size="14" class="-ml-2" />
            </button>
          </div>
        </div>

        <!-- 星期表头 -->
        <div class="grid grid-cols-7 mb-1">
          <div
            v-for="w in WEEKDAYS"
            :key="w"
            class="h-7 flex items-center justify-center text-[11px] font-semibold text-[var(--color-text-faint)]"
          >
            {{ w }}
          </div>
        </div>

        <!-- 日期格子 -->
        <div class="grid grid-cols-7 gap-y-0.5">
          <div
            v-for="(d, i) in cells"
            :key="i"
            :class="cellClasses(d)"
            @click="pickCell(d)"
            @mouseenter="hoverDay = d"
            @mouseleave="hoverDay = null"
          >
            {{ d.date() }}
          </div>
        </div>

        <!-- 快捷 + 状态行 -->
        <div class="mt-3 pt-2 border-t border-[var(--color-border)] flex items-center justify-between gap-2">
          <div class="flex items-center gap-1">
            <button
              type="button"
              class="text-[11px] px-2 py-1 rounded text-[var(--color-text-soft)] hover:bg-[var(--color-surface-soft)] hover:text-[var(--color-primary)] transition-colors"
              @click="pickToday"
            >今天</button>
            <button
              type="button"
              class="text-[11px] px-2 py-1 rounded text-[var(--color-text-soft)] hover:bg-[var(--color-surface-soft)] hover:text-[var(--color-primary)] transition-colors"
              @click="pickThisWeek"
            >本周</button>
            <button
              type="button"
              class="text-[11px] px-2 py-1 rounded text-[var(--color-text-soft)] hover:bg-[var(--color-surface-soft)] hover:text-[var(--color-primary)] transition-colors"
              @click="pickNext7"
            >未来 7 天</button>
          </div>
          <div class="text-[10px] text-[var(--color-text-faint)]">
            {{ pickingEnd ? '选择截止日期' : '选择开始日期' }}
          </div>
        </div>
      </PopoverContent>
    </PopoverPortal>
  </PopoverRoot>
</template>
