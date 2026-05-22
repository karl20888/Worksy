<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { Bell, ClipboardList, Loader2 } from 'lucide-vue-next'
import { useAuthStore } from '@/stores/auth'
import { useNotificationStore } from '@/stores/notification'
import { listProjects, type Project } from '@/api/projects'
import {
  listWorkItems,
  PRIORITY_META,
  STATUS_META,
  TYPE_META,
  type WorkItem,
} from '@/api/workItems'
import { kindLabel, routeForNotification } from '@/api/notifications'
import EmptyArt from '@/components/EmptyArt.vue'
import { UiBadge } from '@/ui'

const auth = useAuthStore()
const notify = useNotificationStore()
const router = useRouter()

const projects = ref<Project[]>([])
const myItems = ref<{ project: Project; items: WorkItem[] }[]>([])
const loading = ref(false)

const greeting = computed(() => {
  const h = new Date().getHours()
  if (h < 6) return '夜深了'
  if (h < 12) return '早上好'
  if (h < 18) return '下午好'
  return '晚上好'
})

const totalMyItems = computed(() =>
  myItems.value.reduce((acc, g) => acc + g.items.length, 0),
)

async function refresh() {
  loading.value = true
  try {
    projects.value = await listProjects()
    const groups = await Promise.all(
      projects.value
        .filter((p) => p.status === 'active')
        .map(async (p) => {
          const items = await listWorkItems(p.id, { assignee: 'me' })
          return { project: p, items: items.filter((i) => i.status !== 'done') }
        }),
    )
    myItems.value = groups.filter((g) => g.items.length > 0)
  } finally {
    loading.value = false
  }
}

onMounted(refresh)

function goItem(p: Project, _w: WorkItem) {
  router.push({ name: 'project-list', params: { id: String(p.id) } })
}

async function clickNotification(id: number) {
  const note = notify.items.find((n) => n.id === id)
  if (!note) return
  if (!note.read_at) await notify.markRead([id])
  const target = routeForNotification(note)
  if (target) await router.push(target)
}

const today = computed(() => {
  const d = new Date()
  const week = ['周日', '周一', '周二', '周三', '周四', '周五', '周六'][d.getDay()]
  return `${d.getFullYear()}年${d.getMonth() + 1}月${d.getDate()}日 · ${week}`
})
</script>

<template>
  <div class="flex flex-col gap-5">
    <!-- ============ Hero ============ -->
    <section
      class="relative overflow-hidden rounded-xl px-8 py-7
             bg-[var(--color-surface)] border border-[var(--color-border)] shadow-[var(--shadow)]"
    >
      <!-- 装饰背景：两团淡色径向渐变 -->
      <div
        class="absolute inset-0 pointer-events-none"
        style="
          background:
            radial-gradient(ellipse at top right, rgba(108, 92, 231, 0.12) 0%, transparent 60%),
            radial-gradient(ellipse at bottom left, rgba(79, 125, 243, 0.10) 0%, transparent 60%);
        "
      />

      <div class="relative">
        <div class="flex items-center gap-3 text-xs tracking-wide text-[var(--color-text-faint)] mb-2">
          <span>{{ today }}</span>
          <span
            v-if="loading"
            class="inline-flex items-center gap-1 text-[var(--color-text-muted)]"
          >
            <Loader2 :size="12" class="animate-spin" />
            刷新中…
          </span>
        </div>

        <h1 class="text-[28px] font-bold tracking-wide m-0 mb-2 text-[var(--color-text)]">
          {{ greeting }}，<span
            class="bg-clip-text text-transparent"
            style="background-image: linear-gradient(135deg, #4f7df3, #6c5ce7);"
          >{{ auth.user?.display_name }}</span> 👋
        </h1>
        <p class="text-sm m-0 mb-5 text-[var(--color-text-muted)]">
          今天有
          <b class="text-[var(--color-text-soft)]">{{ totalMyItems }}</b>
          件事等你处理 ·
          <b class="text-[var(--color-text-soft)]">{{ notify.unread }}</b>
          条未读消息
        </p>

        <div class="grid grid-cols-3 gap-3.5">
          <div
            v-for="m in [
              { label: '我经办的', num: totalMyItems, foot: `分布在 ${myItems.length} 个项目`, accent: 'var(--color-primary)' },
              { label: '未读通知', num: notify.unread, foot: notify.connected ? '实时连接中' : '未连接', accent: 'var(--color-warning)' },
              { label: '参与项目', num: projects.length, foot: '含归档项目', accent: 'var(--color-success)' },
            ]"
            :key="m.label"
            class="relative overflow-hidden px-5 py-4 rounded-lg
                   bg-[var(--color-surface)] border border-[var(--color-border)] shadow-[var(--shadow-sm)]"
          >
            <span class="absolute left-0 top-0 bottom-0 w-[3px]" :style="{ background: m.accent }" />
            <div class="relative">
              <div class="text-[13px] text-[var(--color-text-muted)] mb-1">{{ m.label }}</div>
              <div class="text-[32px] font-extrabold leading-tight mb-1" :style="{ color: m.accent }">
                {{ m.num }}
              </div>
              <div class="text-xs text-[var(--color-text-faint)]">{{ m.foot }}</div>
            </div>
          </div>
        </div>
      </div>
    </section>

    <!-- ============ 双列面板 ============ -->
    <div class="grid grid-cols-12 gap-4">
      <!-- 我的工作项 -->
      <div
        class="col-span-12 lg:col-span-7 rounded-lg bg-[var(--color-surface)] border border-[var(--color-border)] overflow-hidden"
      >
        <div class="flex items-center gap-2 px-4 py-3 border-b border-[var(--color-border)] text-[var(--color-text)] font-semibold">
          <ClipboardList :size="16" class="text-[var(--color-primary)]" />
          分配给我（未完成）
        </div>
        <div class="p-4">
          <EmptyArt
            v-if="myItems.length === 0 && !loading"
            type="box"
            title="清空了！"
            hint="没有指派给你的进行中工作项 🎉"
          />
          <div v-for="g in myItems" :key="g.project.id" class="mb-[18px] last:mb-0">
            <div class="flex items-center gap-2.5 mb-2">
              <span class="px-2 py-0.5 rounded font-bold text-xs bg-[var(--color-primary-soft)] text-[var(--color-primary)]">
                {{ g.project.key }}
              </span>
              <span class="font-semibold text-[var(--color-text)]">{{ g.project.name }}</span>
              <span class="ml-auto text-xs text-[var(--color-text-faint)]">{{ g.items.length }} 项</span>
            </div>
            <button
              v-for="w in g.items"
              :key="w.id"
              type="button"
              class="group relative flex items-center gap-2 w-full pl-4 pr-3 py-2.5 mb-1.5 last:mb-0 rounded-lg
                     border border-[var(--color-border)] bg-[var(--color-surface)] text-left
                     cursor-pointer transition-all
                     hover:border-[var(--color-primary)] hover:translate-x-0.5 hover:shadow-[var(--shadow)]"
              @click="goItem(g.project, w)"
            >
              <span
                class="absolute left-0 top-2 bottom-2 w-[3px] rounded"
                :style="{ background: PRIORITY_META[w.priority].color }"
              />
              <UiBadge :color="TYPE_META[w.type].color">{{ TYPE_META[w.type].label }}</UiBadge>
              <span class="font-mono text-xs text-[var(--color-text-muted)]">{{ w.key }}</span>
              <span class="flex-1 text-[13px] font-medium text-[var(--color-text)] truncate">{{ w.title }}</span>
              <UiBadge :color="STATUS_META[w.status].color">{{ STATUS_META[w.status].label }}</UiBadge>
            </button>
          </div>
        </div>
      </div>

      <!-- 最近通知 -->
      <div
        class="col-span-12 lg:col-span-5 rounded-lg bg-[var(--color-surface)] border border-[var(--color-border)] overflow-hidden"
      >
        <div class="flex items-center gap-2 px-4 py-3 border-b border-[var(--color-border)] text-[var(--color-text)] font-semibold">
          <Bell :size="16" class="text-[var(--color-primary)]" />
          最近通知
          <UiBadge v-if="notify.unread" variant="danger" class="ml-1">{{ notify.unread }}</UiBadge>
        </div>
        <div class="p-4">
          <EmptyArt
            v-if="notify.items.length === 0"
            type="inbox"
            :size="100"
            title="收件箱是空的"
            hint="新通知会实时出现在这里"
          />
          <div v-else class="flex flex-col gap-1 max-h-[420px] overflow-y-auto">
            <button
              v-for="n in notify.items.slice(0, 12)"
              :key="n.id"
              type="button"
              class="flex items-start gap-2.5 w-full text-left px-3 py-2.5 rounded-lg cursor-pointer transition-colors
                     hover:bg-[var(--color-surface-soft)]"
              :class="!n.read_at && 'bg-[var(--color-primary-soft)]'"
              @click="clickNotification(n.id)"
            >
              <span
                class="w-2 h-2 rounded-full mt-2 shrink-0"
                :class="
                  !n.read_at
                    ? 'bg-[var(--color-primary)] shadow-[0_0_0_3px_rgba(79,125,243,0.25)]'
                    : 'bg-[var(--color-border-strong)]'
                "
              />
              <div class="flex-1 min-w-0">
                <div class="flex items-center gap-1.5 mb-0.5">
                  <UiBadge variant="outline">{{ kindLabel(n.kind) }}</UiBadge>
                  <span class="text-[13px] text-[var(--color-text)] truncate">{{ n.title }}</span>
                </div>
                <div class="text-[11px] text-[var(--color-text-faint)]">
                  {{ new Date(n.created_at).toLocaleTimeString() }}
                </div>
              </div>
            </button>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
