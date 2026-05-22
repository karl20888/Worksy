<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import dayjs from 'dayjs'

export interface WgBar {
  id: number
  key: string
  title: string
  start: string
  end: string
  type: string
  status: string
  projectId: number
}

export interface WgItem {
  label: string
  bar: WgBar
}

export interface WgGroup {
  label: string
  items: WgItem[]
}

interface Props {
  groups: WgGroup[]
  timeStart: string
  timeEnd: string
  dayWidth?: number
  rowHeight?: number
  labelWidth?: number
  groupHeaderHeight?: number
  showGroupHeaders?: boolean
}

const props = withDefaults(defineProps<Props>(), {
  dayWidth: 32,
  rowHeight: 36,
  labelWidth: 260,
  groupHeaderHeight: 28,
  showGroupHeaders: true,
})

const emit = defineEmits<{
  barClick: [bar: WgBar]
}>()

const BAR_PALETTE: Record<string, string> = {
  requirement: '#4e7e6b',
  task:        '#4a6db5',
  bug:         '#a55a5a',
}
const BAR_PALETTE_DONE = '#9aa1ad'

const scrollEl = ref<HTMLElement | null>(null)
const containerWidth = ref(0)
let ro: ResizeObserver | null = null

onMounted(() => {
  if (!scrollEl.value) return
  containerWidth.value = scrollEl.value.clientWidth
  ro = new ResizeObserver((entries) => {
    for (const e of entries) containerWidth.value = e.contentRect.width
  })
  ro.observe(scrollEl.value)
})

onBeforeUnmount(() => {
  ro?.disconnect()
  ro = null
})

const days = computed(() => {
  const start = dayjs(props.timeStart)
  const end = dayjs(props.timeEnd)
  if (!start.isValid() || !end.isValid() || end.isBefore(start)) return []
  const n = end.diff(start, 'day') + 1
  return Array.from({ length: n }, (_, i) => start.add(i, 'day'))
})

const effectiveDayWidth = computed(() => {
  if (days.value.length === 0) return props.dayWidth
  if (containerWidth.value <= 0) return props.dayWidth
  const available = Math.max(containerWidth.value - props.labelWidth - 1, 0)
  const stretched = available / days.value.length
  return Math.max(props.dayWidth, stretched)
})

const monthSpans = computed(() => {
  const spans: { label: string; days: number }[] = []
  let cur: { label: string; days: number } | null = null
  for (const d of days.value) {
    const m = d.format('YYYY年M月')
    if (!cur || cur.label !== m) {
      if (cur) spans.push(cur)
      cur = { label: m, days: 1 }
    } else {
      cur.days += 1
    }
  }
  if (cur) spans.push(cur)
  return spans
})

const timelineWidth = computed(() => days.value.length * effectiveDayWidth.value)

function barStyle(bar: WgBar) {
  const dw = effectiveDayWidth.value
  const start = dayjs(bar.start)
  const end = dayjs(bar.end)
  const startOffset = start.diff(dayjs(props.timeStart), 'day')
  const dur = Math.max(end.diff(start, 'day') + 1, 1)
  const isDone = bar.status === 'done'
  return {
    left: `${startOffset * dw + 2}px`,
    width: `${dur * dw - 4}px`,
    background: isDone ? BAR_PALETTE_DONE : (BAR_PALETTE[bar.type] ?? '#4a6db5'),
    opacity: isDone ? 0.55 : 1,
  }
}

const todayOffset = computed(() => {
  const today = dayjs().startOf('day')
  const start = dayjs(props.timeStart)
  const end = dayjs(props.timeEnd)
  if (today.isBefore(start) || today.isAfter(end)) return null
  return today.diff(start, 'day') * effectiveDayWidth.value + effectiveDayWidth.value / 2
})

const totalItems = computed(() => props.groups.reduce((sum, g) => sum + g.items.length, 0))

const isWeekend = (d: dayjs.Dayjs) => {
  const w = d.day()
  return w === 0 || w === 6
}
</script>

<template>
  <div
    class="wgantt"
    :style="{
      '--label-w': labelWidth + 'px',
      '--day-w': dayWidth + 'px',
      '--row-h': rowHeight + 'px',
      '--group-h': groupHeaderHeight + 'px',
    }"
  >
    <div ref="scrollEl" class="wgantt-scroll">
      <div class="wg-grid" :style="{ minWidth: labelWidth + timelineWidth + 'px' }">
        <!-- top-left corner -->
        <div class="wg-corner">
          <span class="wg-corner-text">
            共 {{ totalItems }} 项 · {{ props.groups.length }} 组
          </span>
        </div>

        <!-- top: timeline header -->
        <div class="wg-thead" :style="{ width: timelineWidth + 'px' }">
          <div class="wg-month-row">
            <div
              v-for="(span, i) in monthSpans"
              :key="i"
              class="wg-month-cell"
              :style="{ width: span.days * effectiveDayWidth + 'px' }"
            >
              {{ span.label }}
            </div>
          </div>
          <div class="wg-day-row">
            <div
              v-for="d in days"
              :key="d.format('YYYY-MM-DD')"
              class="wg-day-cell"
              :class="{ weekend: isWeekend(d) }"
              :style="{ width: effectiveDayWidth + 'px' }"
            >
              {{ d.format('D') }}
            </div>
          </div>
        </div>

        <!-- left: label column -->
        <div class="wg-labels">
          <template v-for="(g, gi) in props.groups" :key="gi">
            <div v-if="showGroupHeaders" class="wg-group-label">
              <span class="wg-group-label-dot" />
              {{ g.label }}
              <span class="wg-group-label-count">{{ g.items.length }}</span>
            </div>
            <div
              v-for="(it, ii) in g.items"
              :key="ii"
              class="wg-row-label"
            >
              {{ it.label }}
            </div>
          </template>
        </div>

        <!-- right: bar area -->
        <div class="wg-canvas" :style="{ width: timelineWidth + 'px' }">
          <!-- vertical grid lines -->
          <div class="wg-vlines">
            <div
              v-for="(d, i) in days"
              :key="i"
              class="wg-vline"
              :class="{ weekend: isWeekend(d) }"
              :style="{ left: i * effectiveDayWidth + 'px', width: effectiveDayWidth + 'px' }"
            />
          </div>
          <!-- today line -->
          <div
            v-if="todayOffset !== null"
            class="wg-today"
            :style="{ left: todayOffset + 'px' }"
          >
            <span class="wg-today-tag">今</span>
          </div>
          <!-- rows -->
          <template v-for="(g, gi) in props.groups" :key="gi">
            <div v-if="showGroupHeaders" class="wg-group-row"></div>
            <div
              v-for="(it, ii) in g.items"
              :key="ii"
              class="wg-bar-row"
            >
              <div
                class="wg-bar"
                :style="barStyle(it.bar)"
                :title="`${it.bar.key} ${it.bar.title}`"
                @click="emit('barClick', it.bar)"
              >
                <span class="wg-bar-label">{{ it.bar.title }}</span>
              </div>
            </div>
          </template>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.wgantt {
  border: 1px solid var(--color-border);
  border-radius: 8px;
  background: var(--color-surface);
  overflow: hidden;
}
.wgantt-scroll {
  max-height: 64vh;
  overflow: auto;
}
.wg-grid {
  display: grid;
  grid-template-columns: var(--label-w) 1fr;
  grid-template-rows: 50px auto;
}

/* top-left corner */
.wg-corner {
  grid-column: 1;
  grid-row: 1;
  position: sticky;
  top: 0;
  left: 0;
  z-index: 30;
  background: var(--color-surface-soft);
  border-right: 1px solid var(--color-border);
  border-bottom: 1px solid var(--color-border);
  display: flex;
  align-items: center;
  padding: 0 14px;
}
.wg-corner-text {
  font-size: 11px;
  color: var(--color-text-muted);
}

/* timeline header */
.wg-thead {
  grid-column: 2;
  grid-row: 1;
  position: sticky;
  top: 0;
  z-index: 20;
  background: var(--color-surface-soft);
  border-bottom: 1px solid var(--color-border);
}
.wg-month-row {
  display: flex;
  height: 24px;
  border-bottom: 1px solid var(--color-border);
}
.wg-month-cell {
  flex-shrink: 0;
  font-size: 12px;
  font-weight: 700;
  color: var(--color-text-soft);
  display: flex;
  align-items: center;
  justify-content: center;
  border-right: 1px solid var(--color-border);
}
.wg-month-cell:last-child {
  border-right: none;
}
.wg-day-row {
  display: flex;
  height: 26px;
}
.wg-day-cell {
  flex-shrink: 0;
  font-size: 11px;
  color: var(--color-text-muted);
  display: flex;
  align-items: center;
  justify-content: center;
  border-right: 1px solid var(--color-border);
}
.wg-day-cell:last-child {
  border-right: none;
}
.wg-day-cell.weekend {
  background: rgba(120, 130, 150, 0.06);
}

/* left labels column */
.wg-labels {
  grid-column: 1;
  grid-row: 2;
  position: sticky;
  left: 0;
  z-index: 10;
  background: var(--color-surface-soft);
  border-right: 1px solid var(--color-border);
}
.wg-group-label {
  height: var(--group-h);
  padding: 0 12px;
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  font-weight: 700;
  color: var(--color-primary);
  background: var(--color-surface);
  border-top: 2px solid var(--color-primary);
  border-bottom: 1px solid var(--color-border);
}
.wg-group-label:first-child {
  border-top: none;
}
.wg-group-label-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--color-primary);
}
.wg-group-label-count {
  margin-left: auto;
  font-size: 11px;
  font-weight: 500;
  color: var(--color-text-muted);
  background: var(--color-surface-soft);
  border-radius: 10px;
  padding: 1px 8px;
}
.wg-row-label {
  height: var(--row-h);
  padding: 0 12px;
  display: flex;
  align-items: center;
  font-size: 12px;
  color: var(--color-text);
  border-bottom: 1px solid var(--color-border);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  font-family: 'SFMono-Regular', Consolas, monospace;
}

/* right bar area */
.wg-canvas {
  grid-column: 2;
  grid-row: 2;
  position: relative;
}
.wg-vlines {
  position: absolute;
  inset: 0;
  pointer-events: none;
  z-index: 0;
}
.wg-vline {
  position: absolute;
  top: 0;
  bottom: 0;
  border-right: 1px solid var(--color-border);
  opacity: 0.35;
}
.wg-vline.weekend {
  background: rgba(120, 130, 150, 0.05);
}
.wg-today {
  position: absolute;
  top: 0;
  bottom: 0;
  width: 2px;
  background: #ff7849;
  z-index: 6;
  pointer-events: none;
}
.wg-today-tag {
  position: absolute;
  top: 2px;
  left: -7px;
  background: #ff7849;
  color: #fff;
  font-size: 10px;
  font-weight: 700;
  padding: 1px 4px;
  border-radius: 3px;
  line-height: 1;
}

.wg-group-row {
  height: var(--group-h);
  border-bottom: 1px solid var(--color-border);
  position: relative;
}
.wg-bar-row {
  height: var(--row-h);
  border-bottom: 1px solid var(--color-border);
  position: relative;
}
.wg-bar {
  position: absolute;
  top: 50%;
  transform: translateY(-50%);
  height: 24px;
  border-radius: 4px;
  color: #fff;
  display: flex;
  align-items: center;
  cursor: pointer;
  z-index: 3;
  transition: filter 0.15s, transform 0.15s, box-shadow 0.15s;
  box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.1);
}
.wg-bar:hover {
  filter: brightness(1.12);
  transform: translateY(calc(-50% - 1px));
  z-index: 5;
  box-shadow:
    inset 0 0 0 1px rgba(255, 255, 255, 0.15),
    0 2px 8px rgba(0, 0, 0, 0.15);
}
.wg-bar-label {
  font-size: 12px;
  font-weight: 500;
  letter-spacing: 0.2px;
  padding: 0 8px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  max-width: 100%;
}
</style>
