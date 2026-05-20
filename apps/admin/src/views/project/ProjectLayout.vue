<script setup lang="ts">
import { computed, onBeforeUnmount, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useProjectStore } from '@/stores/project'
import { ROLE_LABELS } from '@/api/members'

const route = useRoute()
const router = useRouter()
const store = useProjectStore()

const projectId = computed(() => Number(route.params.id))

watch(
  projectId,
  async (id) => {
    if (!Number.isFinite(id)) return
    await store.enter(id)
  },
  { immediate: true },
)

onBeforeUnmount(() => {
  store.leave()
})

const activeTab = computed(() => (route.name as string) ?? 'project-overview')

function onTabChange(name: string) {
  router.push({ name, params: { id: projectId.value } })
}
</script>

<template>
  <div v-loading="store.loading && !store.current" class="project-layout">
    <template v-if="store.current">
      <div class="proj-head">
        <div class="left">
          <el-tag class="key-tag" size="default">{{ store.current.key }}</el-tag>
          <div>
            <div class="name">{{ store.current.name }}</div>
            <div class="text-muted desc">{{ store.current.description || '（暂无描述）' }}</div>
          </div>
        </div>
        <div class="right">
          <el-tag v-if="store.current.my_role" size="small" type="info">
            我的角色：{{ ROLE_LABELS[store.current.my_role] }}
          </el-tag>
          <el-tag v-if="store.current.status === 'archived'" size="small" type="warning">已归档</el-tag>
        </div>
      </div>

      <el-tabs :model-value="activeTab" class="tabs" @tab-change="(n: string | number) => onTabChange(String(n))">
        <el-tab-pane label="概览" name="project-overview" />
        <el-tab-pane label="看板" name="project-board" />
        <el-tab-pane label="列表" name="project-list" />
        <el-tab-pane label="迭代" name="project-iterations" />
        <el-tab-pane label="甘特" name="project-gantt" />
        <el-tab-pane label="文档" name="project-docs" />
        <el-tab-pane label="成员" name="project-members" />
      </el-tabs>

      <div class="tab-content">
        <router-view />
      </div>
    </template>
  </div>
</template>

<style scoped>
.project-layout {
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.proj-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 12px 16px;
  background: var(--worksy-surface);
  border-radius: 8px;
  border: 1px solid var(--worksy-border);
}
.left {
  display: flex;
  align-items: center;
  gap: 12px;
}
.key-tag {
  font-weight: 700;
  font-size: 14px;
}
.name {
  font-size: 18px;
  font-weight: 600;
}
.desc {
  font-size: 13px;
}
.right {
  display: flex;
  gap: 6px;
}
.tabs {
  margin: -8px 0 -16px;
}
.tab-content {
  min-height: 200px;
}
</style>
