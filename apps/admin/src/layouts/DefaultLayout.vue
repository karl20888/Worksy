<script setup lang="ts">
import { computed } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useAuthStore } from '@/stores/auth'
import { useNotificationStore } from '@/stores/notification'
import NotificationBell from '@/components/NotificationBell.vue'

const route = useRoute()
const router = useRouter()
const auth = useAuthStore()
const notify = useNotificationStore()

const displayName = computed(() => auth.user?.display_name ?? auth.user?.username ?? '未登录')
const roleLabel = computed(() =>
  auth.user?.system_role === 'super_admin' ? '系统管理员' : '成员',
)

const activeMenu = computed(() => {
  if (route.path.startsWith('/projects')) return '/projects'
  if (route.path.startsWith('/dashboard')) return '/dashboard'
  return route.path
})

async function onLogout() {
  notify.disconnect()
  notify.clearLocal()
  auth.logout()
  await router.push({ name: 'login' })
}
</script>

<template>
  <el-container class="layout">
    <el-header class="topbar">
      <div class="brand">
        <div class="logo">W</div>
        <span class="brand-text">Worksy</span>
        <span class="brand-tag">敏捷协作工作台</span>
      </div>
      <div class="topbar-right">
      <NotificationBell />
      <el-dropdown trigger="click" @command="(c: string) => c === 'logout' && onLogout()">
        <span class="user">
          <el-avatar :size="32">{{ displayName.slice(0, 1).toUpperCase() }}</el-avatar>
          <span class="user-name">{{ displayName }}</span>
          <el-tag size="small" :type="auth.isSuperAdmin ? 'danger' : 'info'">
            {{ roleLabel }}
          </el-tag>
        </span>
        <template #dropdown>
          <el-dropdown-menu>
            <el-dropdown-item command="logout">
              <el-icon><SwitchButton /></el-icon>
              退出登录
            </el-dropdown-item>
          </el-dropdown-menu>
        </template>
      </el-dropdown>
      </div>
    </el-header>

    <el-container class="body">
      <el-aside class="sidebar" width="200px">
        <el-menu :default-active="activeMenu" router>
          <el-menu-item index="/">
            <el-icon><HomeFilled /></el-icon>
            <span>工作台</span>
          </el-menu-item>
          <el-menu-item index="/projects">
            <el-icon><Folder /></el-icon>
            <span>项目</span>
          </el-menu-item>
          <el-menu-item index="/dashboard">
            <el-icon><DataAnalysis /></el-icon>
            <span>老板驾驶舱</span>
          </el-menu-item>
        </el-menu>
      </el-aside>

      <el-main class="main">
        <router-view />
      </el-main>
    </el-container>
  </el-container>
</template>

<style scoped>
.layout {
  height: 100vh;
}
.topbar {
  background: var(--worksy-surface);
  border-bottom: 1px solid var(--worksy-border);
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 20px;
}
.brand {
  display: flex;
  align-items: center;
  gap: 10px;
}
.logo {
  width: 32px;
  height: 32px;
  background: var(--worksy-primary);
  color: #fff;
  font-weight: 700;
  border-radius: 6px;
  display: flex;
  align-items: center;
  justify-content: center;
}
.brand-text {
  font-weight: 700;
  font-size: 18px;
}
.brand-tag {
  color: var(--worksy-text-muted);
  font-size: 13px;
}
.topbar-right {
  display: flex;
  align-items: center;
  gap: 8px;
}
.user {
  display: flex;
  align-items: center;
  gap: 8px;
  cursor: pointer;
}
.user-name {
  font-weight: 500;
}
.body {
  height: calc(100vh - 60px);
}
.sidebar {
  background: var(--worksy-surface);
  border-right: 1px solid var(--worksy-border);
}
.main {
  background: var(--worksy-bg);
  padding: 24px;
  overflow-y: auto;
}
</style>
