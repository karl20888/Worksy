<script setup lang="ts">
import { onMounted } from 'vue'
import { useAuthStore } from '@/stores/auth'
import { useNotificationStore } from '@/stores/notification'

const auth = useAuthStore()
const notify = useNotificationStore()

onMounted(async () => {
  if (auth.token && !auth.user) {
    try {
      await auth.fetchMe()
    } catch {
      auth.logout()
    }
  }
  if (auth.isAuthenticated) {
    await notify.refresh()
    await notify.connect()
  }
})
</script>

<template>
  <router-view />
</template>
