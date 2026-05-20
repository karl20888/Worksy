import { defineStore } from 'pinia'
import { ref } from 'vue'
import { fetchEventSource } from '@microsoft/fetch-event-source'
import {
  listNotifications,
  markRead as apiMarkRead,
  unreadCount as apiUnreadCount,
  type NotificationView,
} from '@/api/notifications'

const STREAM_URL = '/api/notifications/stream'
const MAX_KEEP = 50

class FatalError extends Error {}

export const useNotificationStore = defineStore('notification', () => {
  const items = ref<NotificationView[]>([])
  const unread = ref(0)
  const connected = ref(false)

  let controller: AbortController | null = null

  function token() {
    return localStorage.getItem('worksy_token') ?? ''
  }

  async function refresh() {
    try {
      items.value = await listNotifications(false, MAX_KEEP)
      unread.value = await apiUnreadCount()
    } catch {
      // 静默：可能未登录或网络不通
    }
  }

  function applyEvent(evt: NotificationView) {
    items.value.unshift(evt)
    if (items.value.length > MAX_KEEP) items.value.length = MAX_KEEP
    unread.value += 1
  }

  async function connect() {
    if (controller || !token()) return
    controller = new AbortController()

    fetchEventSource(STREAM_URL, {
      signal: controller.signal,
      headers: { Authorization: `Bearer ${token()}` },
      openWhenHidden: true,
      async onopen(resp) {
        if (resp.ok) {
          connected.value = true
        } else if (resp.status === 401) {
          throw new FatalError('unauthorized')
        } else {
          // 让 fetch-event-source 默认走重连退避
        }
      },
      onmessage(msg) {
        if (msg.event === 'notification' && msg.data) {
          try {
            const evt = JSON.parse(msg.data) as NotificationView
            applyEvent(evt)
          } catch {
            /* ignore */
          }
        }
        // hello / lag / ping 事件忽略
      },
      onerror(err) {
        connected.value = false
        if (err instanceof FatalError) {
          // 不再重连
          throw err
        }
        // 让库继续重连（默认指数退避）
      },
      onclose() {
        connected.value = false
      },
    }).catch(() => {
      /* 静默 */
    })
  }

  function disconnect() {
    if (controller) {
      controller.abort()
      controller = null
    }
    connected.value = false
  }

  async function markRead(ids?: number[]) {
    if (ids && ids.length > 0) {
      await apiMarkRead({ ids })
      const set = new Set(ids)
      const now = new Date().toISOString()
      for (const it of items.value) {
        if (set.has(it.id) && !it.read_at) {
          it.read_at = now
        }
      }
      unread.value = items.value.filter((i) => !i.read_at).length
      // 服务端可能存在更老的未读未在本地列表，刷一次准确数
      unread.value = await apiUnreadCount()
    } else {
      await apiMarkRead({ all: true })
      const now = new Date().toISOString()
      for (const it of items.value) {
        if (!it.read_at) it.read_at = now
      }
      unread.value = 0
    }
  }

  function clearLocal() {
    items.value = []
    unread.value = 0
  }

  return {
    items,
    unread,
    connected,
    refresh,
    connect,
    disconnect,
    markRead,
    clearLocal,
  }
})
