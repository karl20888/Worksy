<script setup lang="ts">
import { computed, onMounted, onBeforeUnmount, ref } from 'vue'
import { useRouter } from 'vue-router'
import { Bell, Check } from 'lucide-vue-next'
import {
  PopoverRoot,
  PopoverTrigger,
  PopoverPortal,
  PopoverContent,
} from 'reka-ui'
import { useNotificationStore } from '@/stores/notification'
import { useAuthStore } from '@/stores/auth'
import { kindLabel, routeForNotification, type NotificationView } from '@/api/notifications'
import EmptyArt from '@/components/EmptyArt.vue'
import { UiBadge } from '@/ui'

const store = useNotificationStore()
const auth = useAuthStore()
const router = useRouter()

const open = ref(false)

onMounted(async () => {
  if (auth.isAuthenticated) {
    await store.refresh()
    await store.connect()
  }
})

onBeforeUnmount(() => {
  store.disconnect()
})

const badgeText = computed(() => (store.unread > 99 ? '99+' : String(store.unread)))

async function onClickItem(n: NotificationView) {
  if (!n.read_at) {
    await store.markRead([n.id])
  }
  const target = routeForNotification(n)
  if (target) {
    open.value = false
    await router.push(target)
  }
}

async function onMarkAll() {
  await store.markRead()
}

function timeAgo(iso: string): string {
  const dt = new Date(iso).getTime()
  const diff = (Date.now() - dt) / 1000
  if (diff < 60) return '刚刚'
  if (diff < 3600) return `${Math.floor(diff / 60)} 分钟前`
  if (diff < 86400) return `${Math.floor(diff / 3600)} 小时前`
  if (diff < 86400 * 7) return `${Math.floor(diff / 86400)} 天前`
  return new Date(iso).toLocaleDateString()
}
</script>

<template>
  <PopoverRoot v-model:open="open">
    <PopoverTrigger as-child>
      <button
        type="button"
        class="relative inline-flex items-center justify-center w-9 h-9 rounded-full cursor-pointer
               text-[var(--color-text-soft)] hover:bg-[var(--color-surface-soft)] transition-colors
               outline-none focus-visible:ring-2 focus-visible:ring-[var(--color-primary)]"
        :class="!store.connected && 'opacity-70'"
      >
        <Bell :size="18" />
        <span
          v-if="store.unread > 0"
          class="absolute -top-0.5 -right-0.5 inline-flex items-center justify-center min-w-[16px] h-[16px] px-1
                 rounded-full text-[10px] font-bold text-white bg-[var(--color-danger)] border border-[var(--color-surface)]"
        >
          {{ badgeText }}
        </span>
      </button>
    </PopoverTrigger>

    <PopoverPortal>
      <PopoverContent
        align="end"
        :side-offset="6"
        class="z-50 w-[380px] rounded-lg p-2.5
               bg-[var(--color-surface)] border border-[var(--color-border)] shadow-[var(--shadow-lg)]"
      >
        <div class="flex items-center justify-between gap-2 pb-2 mb-1 border-b border-[var(--color-border)]">
          <div class="font-semibold text-sm text-[var(--color-text)]">通知中心</div>
          <div class="flex items-center gap-2">
            <span
              class="text-xs relative pl-3"
              :class="store.connected ? 'text-[var(--color-success)]' : 'text-[var(--color-text-muted)]'"
            >
              <span
                class="absolute left-0 top-1/2 -translate-y-1/2 w-2 h-2 rounded-full"
                :class="store.connected ? 'bg-[var(--color-success)]' : 'bg-[var(--color-border-strong)]'"
              />
              {{ store.connected ? '已连接' : '未连接' }}
            </span>
            <button
              v-if="store.unread > 0"
              type="button"
              class="inline-flex items-center gap-1 text-xs text-[var(--color-primary)] hover:underline cursor-pointer"
              @click="onMarkAll"
            >
              <Check :size="12" />
              全部已读
            </button>
          </div>
        </div>

        <div class="max-h-[480px] overflow-y-auto flex flex-col">
          <EmptyArt v-if="store.items.length === 0" type="inbox" title="还没有通知" />
          <button
            v-for="n in store.items"
            :key="n.id"
            type="button"
            class="text-left p-2.5 rounded-md cursor-pointer mb-1 transition-colors text-[var(--color-text)]
                   hover:bg-[var(--color-surface-soft)]"
            :class="!n.read_at && 'bg-[var(--color-primary-soft)]'"
            @click="onClickItem(n)"
          >
            <UiBadge variant="outline" class="mb-1">{{ kindLabel(n.kind) }}</UiBadge>
            <div class="text-[13px] font-medium">{{ n.title }}</div>
            <div v-if="n.body" class="text-xs mt-0.5 text-[var(--color-text-muted)] truncate">{{ n.body }}</div>
            <div class="text-[11px] mt-1 text-[var(--color-text-faint)]">{{ timeAgo(n.created_at) }}</div>
          </button>
        </div>
      </PopoverContent>
    </PopoverPortal>
  </PopoverRoot>
</template>
