<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { useAuthStore } from '@/stores/auth'
import { useNotificationStore } from '@/stores/notification'
import { listProjects, type Project } from '@/api/projects'
import {
  listWorkItems,
  PRIORITY_META,
  STATUS_META,
  TYPE_META,
  type WorkItem,
  type WorkItemPriority,
  type WorkItemStatus,
  type WorkItemType,
} from '@/api/workItems'
import { kindLabel, routeForNotification } from '@/api/notifications'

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
          // 只保留未完成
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
</script>

<template>
  <div class="workspace" v-loading="loading">
    <el-card shadow="never" class="hero">
      <h1>{{ greeting }}，{{ auth.user?.display_name }} 👋</h1>
      <div class="hero-stats">
        <div class="stat">
          <span class="num">{{ totalMyItems }}</span>
          <span class="text-muted">我经办的</span>
        </div>
        <div class="stat">
          <span class="num">{{ notify.unread }}</span>
          <span class="text-muted">未读通知</span>
        </div>
        <div class="stat">
          <span class="num">{{ projects.length }}</span>
          <span class="text-muted">我参与的项目</span>
        </div>
      </div>
    </el-card>

    <el-row :gutter="16" class="cards">
      <el-col :span="14">
        <el-card shadow="never">
          <template #header>
            <div class="card-title">
              <el-icon><DocumentCopy /></el-icon>
              分配给我（未完成）
            </div>
          </template>
          <el-empty v-if="myItems.length === 0" description="没有指派给你的进行中工作项" />
          <div v-for="g in myItems" :key="g.project.id" class="proj-group">
            <div class="proj-header">
              <el-tag size="small">{{ g.project.key }}</el-tag>
              <span class="proj-name">{{ g.project.name }}</span>
            </div>
            <div
              v-for="w in g.items"
              :key="w.id"
              class="wi-row"
              @click="goItem(g.project, w)"
            >
              <el-tag
                size="small"
                :style="{
                  background: TYPE_META[w.type as WorkItemType].color + '22',
                  color: TYPE_META[w.type as WorkItemType].color,
                  border: 'none',
                }"
              >
                {{ TYPE_META[w.type as WorkItemType].label }}
              </el-tag>
              <span class="wi-key">{{ w.key }}</span>
              <span class="wi-title">{{ w.title }}</span>
              <el-tag
                size="small"
                :style="{
                  background: STATUS_META[w.status as WorkItemStatus].bg,
                  color: STATUS_META[w.status as WorkItemStatus].color,
                  border: 'none',
                }"
              >
                {{ STATUS_META[w.status as WorkItemStatus].label }}
              </el-tag>
              <el-tag
                size="small"
                effect="dark"
                :color="PRIORITY_META[w.priority as WorkItemPriority].color"
                style="color: #fff"
              >
                {{ PRIORITY_META[w.priority as WorkItemPriority].label }}
              </el-tag>
            </div>
          </div>
        </el-card>
      </el-col>
      <el-col :span="10">
        <el-card shadow="never">
          <template #header>
            <div class="card-title">
              <el-icon><Bell /></el-icon>
              最近通知
              <el-tag v-if="notify.unread" size="small" type="danger" style="margin-left: 6px">
                {{ notify.unread }} 未读
              </el-tag>
            </div>
          </template>
          <el-empty v-if="notify.items.length === 0" description="尚未收到通知" :image-size="60" />
          <div v-else class="notif-list">
            <div
              v-for="n in notify.items.slice(0, 12)"
              :key="n.id"
              class="notif-row"
              :class="{ unread: !n.read_at }"
              @click="clickNotification(n.id)"
            >
              <el-tag size="small" type="info" effect="plain">{{ kindLabel(n.kind) }}</el-tag>
              <span class="notif-title">{{ n.title }}</span>
              <span class="text-muted notif-time">{{ new Date(n.created_at).toLocaleTimeString() }}</span>
            </div>
          </div>
        </el-card>
      </el-col>
    </el-row>
  </div>
</template>

<style scoped>
.workspace {
  display: flex;
  flex-direction: column;
  gap: 16px;
}
.hero h1 {
  margin: 0 0 12px;
  font-size: 22px;
}
.hero-stats {
  display: flex;
  gap: 36px;
}
.stat {
  display: flex;
  align-items: baseline;
  gap: 8px;
}
.stat .num {
  font-size: 26px;
  font-weight: 700;
  color: var(--worksy-primary);
}
.card-title {
  display: flex;
  align-items: center;
  gap: 6px;
  font-weight: 600;
}
.proj-group {
  margin-bottom: 16px;
}
.proj-header {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 8px;
}
.proj-name {
  font-weight: 600;
}
.wi-row {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 10px;
  border: 1px solid var(--worksy-border);
  border-radius: 6px;
  margin-bottom: 6px;
  cursor: pointer;
  transition: background 0.15s;
}
.wi-row:hover {
  background: #f7faff;
}
.wi-key {
  font-family: 'SFMono-Regular', Consolas, monospace;
  font-size: 12px;
  color: var(--worksy-text-muted);
}
.wi-title {
  flex: 1;
  font-size: 13px;
  font-weight: 500;
}
.notif-list {
  display: flex;
  flex-direction: column;
  gap: 6px;
  max-height: 360px;
  overflow-y: auto;
}
.notif-row {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 8px 10px;
  border-radius: 6px;
  cursor: pointer;
}
.notif-row:hover {
  background: #f7faff;
}
.notif-row.unread {
  background: linear-gradient(to right, #ecf5ff 0%, transparent 100%);
}
.notif-title {
  flex: 1;
  font-size: 13px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.notif-time {
  font-size: 11px;
}
</style>
