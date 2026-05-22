<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { Loader2 } from 'lucide-vue-next'
import { fetchOverview, type OverviewResponse } from '@/api/dashboard'
import { STATUS_META } from '@/api/workItems'
import EmptyArt from '@/components/EmptyArt.vue'

const router = useRouter()
const data = ref<OverviewResponse | null>(null)
const loading = ref(false)

async function refresh() {
  loading.value = true
  try {
    data.value = await fetchOverview()
  } finally {
    loading.value = false
  }
}

onMounted(refresh)

function goProject(id: number) {
  router.push({ name: 'project-overview', params: { id: String(id) } })
}

function projectAccent(key: string): string {
  const palette = [
    '#4a6db5', '#4e7e6b', '#9a6b3b', '#7b5b9a',
    '#3f7180', '#a55a5a', '#5d6280',
  ]
  let hash = 0
  for (const c of key) hash = (hash * 31 + c.charCodeAt(0)) % 1000003
  return palette[hash % palette.length]
}

const ringCircumference = 2 * Math.PI * 32
function ringDash(percent: number) {
  return `${(percent / 100) * ringCircumference} ${ringCircumference}`
}
</script>

<template>
  <div class="flex flex-col gap-[18px]">
    <div
      v-if="loading"
      class="inline-flex items-center gap-1.5 text-sm text-[var(--color-text-muted)]"
    >
      <Loader2 :size="14" class="animate-spin" />
      加载中…
    </div>

    <!-- 5 张数字卡 -->
    <div v-if="data" class="grid gap-3.5" style="grid-template-columns: repeat(4, 1fr) 1.4fr;">
      <div
        v-for="m in [
          { label: '参与项目',    num: data.totals.projects,         accent: 'var(--color-primary)' },
          { label: '工作项总数',  num: data.totals.total_work_items, accent: '#6c7a93' },
          { label: '已完成',      num: data.totals.done,             accent: 'var(--color-success)' },
          { label: '未关闭 Bug',  num: data.totals.open_bugs,        accent: 'var(--color-danger)' },
        ]"
        :key="m.label"
        class="relative overflow-hidden px-[18px] py-4 rounded-lg bg-[var(--color-surface)] border border-[var(--color-border)]"
      >
        <span class="absolute left-0 top-0 bottom-0 w-1" :style="{ background: m.accent }" />
        <div class="text-[13px] text-[var(--color-text-muted)] mb-1.5">{{ m.label }}</div>
        <div class="text-[30px] font-extrabold leading-tight text-[var(--color-text)]">{{ m.num }}</div>
      </div>

      <div
        class="relative overflow-hidden px-[18px] py-4 rounded-lg bg-[var(--color-surface)] border border-[var(--color-border)]"
      >
        <span class="absolute left-0 top-0 bottom-0 w-1 bg-[var(--color-primary)]" />
        <div class="text-[13px] text-[var(--color-text-muted)] mb-1.5">整体进度</div>
        <div
          class="text-[30px] font-extrabold leading-tight mb-2 bg-clip-text text-transparent"
          style="background-image: linear-gradient(135deg, #4f7df3, #6c5ce7);"
        >
          {{ data.totals.progress.toFixed(1) }}%
        </div>
        <div class="h-2.5 rounded-full bg-[var(--color-surface-soft)] overflow-hidden">
          <div
            class="h-full bg-[var(--color-primary)] rounded-full transition-[width] duration-500 ease-out"
            :style="{ width: data.totals.progress + '%' }"
          />
        </div>
      </div>
    </div>

    <h3 class="m-0 text-base font-semibold text-[var(--color-text)]">📁 项目卡片</h3>

    <EmptyArt v-if="data && data.projects.length === 0" type="box" title="还没有参与任何项目" />

    <div v-else class="grid gap-4" style="grid-template-columns: repeat(auto-fill, minmax(310px, 1fr));">
      <div
        v-for="p in data?.projects ?? []"
        :key="p.id"
        class="rounded-xl border border-[var(--color-border)] bg-[var(--color-surface)] overflow-hidden cursor-pointer shadow-[var(--shadow-sm)] transition-all hover:-translate-y-0.5 hover:shadow-[var(--shadow-lg)] hover:border-[var(--color-primary)]"
        @click="goProject(p.id)"
      >
        <div class="relative px-[18px] py-4 text-white" :style="{ background: projectAccent(p.key) }">
          <div class="flex items-center gap-1.5 mb-2.5">
            <span class="inline-block px-2 py-[3px] rounded-md font-bold text-xs bg-white/[0.22] border border-white/30">
              {{ p.key }}
            </span>
            <span
              v-if="p.status === 'archived'"
              class="inline-block px-2 py-[3px] rounded-md font-semibold text-[11px] bg-white/[0.18] border border-white/20"
            >
              已归档
            </span>
          </div>
          <div class="text-[17px] font-bold tracking-wide">{{ p.name }}</div>
          <div
            class="absolute -bottom-px left-0 right-0 h-3.5 bg-[var(--color-surface)]"
            style="clip-path: polygon(0 100%, 100% 100%, 100% 0, 0 60%);"
          />
        </div>

        <div class="flex items-center gap-[18px] p-[18px]">
          <div class="relative w-[88px] h-[88px] shrink-0">
            <svg class="w-[88px] h-[88px] -rotate-90" viewBox="0 0 80 80">
              <circle cx="40" cy="40" r="32" fill="none" stroke="var(--color-border)" stroke-width="8" />
              <circle
                cx="40" cy="40" r="32"
                fill="none"
                stroke="var(--color-primary)"
                stroke-width="8"
                stroke-linecap="round"
                class="transition-[stroke-dasharray] duration-500 ease-out"
                :stroke-dasharray="ringDash(p.progress)"
              />
            </svg>
            <div class="absolute inset-0 flex flex-col items-center justify-center">
              <div class="text-lg font-extrabold leading-none text-[var(--color-primary)]">
                {{ p.progress.toFixed(0) }}<small class="text-[10px] font-semibold">%</small>
              </div>
              <div class="text-[10px] mt-0.5 text-[var(--color-text-faint)]">完成度</div>
            </div>
          </div>
          <div class="flex-1 grid grid-cols-2 gap-y-1 gap-x-3.5">
            <div
              v-for="s in (['backlog','doing','reviewing','done'] as const)"
              :key="s"
              class="flex items-center justify-between text-xs"
            >
              <span class="font-medium" :style="{ color: STATUS_META[s].color }">{{ STATUS_META[s].label }}</span>
              <span class="font-bold text-[var(--color-text)]">{{ p[s] }}</span>
            </div>
          </div>
        </div>

        <div
          class="flex justify-between items-center px-[18px] py-2.5 border-t border-[var(--color-border)] bg-[var(--color-surface-soft)] text-xs"
        >
          <div class="text-[var(--color-text-soft)]">
            <span v-if="p.current_iteration">📍 {{ p.current_iteration.name }}</span>
            <span v-else class="text-[var(--color-text-faint)]">暂无迭代</span>
          </div>
          <div class="flex items-center gap-2.5">
            <span
              v-if="p.bug_open > 0"
              class="px-2 py-0.5 rounded-full font-semibold bg-[var(--color-danger-soft)] text-[var(--color-danger)]"
            >
              🐛 {{ p.bug_open }}
            </span>
            <span class="text-[var(--color-text-faint)]">{{ p.member_count }} 人</span>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
