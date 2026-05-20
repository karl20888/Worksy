<script setup lang="ts">
import { computed, onMounted, onBeforeUnmount } from 'vue'
import { useRouter } from 'vue-router'
import { Bell, Check } from '@element-plus/icons-vue'
import { useNotificationStore } from '@/stores/notification'
import { useAuthStore } from '@/stores/auth'
import { kindLabel, routeForNotification, type NotificationView } from '@/api/notifications'

const store = useNotificationStore()
const auth = useAuthStore()
const router = useRouter()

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
  // 标记已读
  if (!n.read_at) {
    await store.markRead([n.id])
  }
  // 跳转
  const target = routeForNotification(n)
  if (target) {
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
  <el-popover
    placement="bottom-end"
    :width="380"
    trigger="click"
    popper-class="notify-popover"
  >
    <template #reference>
      <span class="bell" :class="{ disconnected: !store.connected }">
        <el-badge :value="store.unread" :hidden="store.unread === 0" :max="99">
          <el-icon :size="20"><Bell /></el-icon>
        </el-badge>
      </span>
    </template>

    <div class="head">
      <div class="title">通知中心</div>
      <div class="head-right">
        <span class="text-muted dot" :class="{ live: store.connected }">
          {{ store.connected ? '已连接' : '未连接' }}
        </span>
        <el-button
          v-if="store.unread > 0"
          link
          size="small"
          :icon="Check"
          @click="onMarkAll"
        >
          全部已读
        </el-button>
      </div>
    </div>

    <div class="list">
      <el-empty v-if="store.items.length === 0" description="还没有通知" :image-size="60" />
      <div
        v-for="n in store.items"
        :key="n.id"
        class="item"
        :class="{ unread: !n.read_at }"
        @click="onClickItem(n)"
      >
        <el-tag size="small" type="info" effect="plain" class="kind-tag">
          {{ kindLabel(n.kind) }}
        </el-tag>
        <div class="title-line">{{ n.title }}</div>
        <div v-if="n.body" class="text-muted body">{{ n.body }}</div>
        <div class="text-muted time">{{ timeAgo(n.created_at) }}</div>
      </div>
    </div>

    <span style="display: none">{{ badgeText }}</span>
  </el-popover>
</template>

<style scoped>
.bell {
  cursor: pointer;
  display: inline-flex;
  align-items: center;
  padding: 0 8px;
}
.bell.disconnected {
  opacity: 0.7;
}
.head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  border-bottom: 1px solid var(--worksy-border);
  padding: 4px 0 8px;
  margin-bottom: 4px;
}
.title {
  font-weight: 600;
  font-size: 14px;
}
.head-right {
  display: flex;
  align-items: center;
  gap: 8px;
}
.dot {
  font-size: 12px;
  position: relative;
  padding-left: 12px;
}
.dot::before {
  content: '';
  position: absolute;
  left: 0;
  top: 50%;
  transform: translateY(-50%);
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: #c0c4cc;
}
.dot.live::before {
  background: #67c23a;
}
.list {
  max-height: 480px;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
}
.item {
  padding: 8px 10px;
  border-radius: 6px;
  cursor: pointer;
  margin-bottom: 4px;
  transition: background 0.15s;
}
.item:hover {
  background: #f7faff;
}
.item.unread {
  background: linear-gradient(to right, #ecf5ff 0%, transparent 100%);
}
.kind-tag {
  margin-bottom: 4px;
}
.title-line {
  font-size: 13px;
  font-weight: 500;
}
.body {
  font-size: 12px;
  margin-top: 2px;
}
.time {
  font-size: 11px;
  margin-top: 4px;
}
</style>
