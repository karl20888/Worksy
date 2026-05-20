<script setup lang="ts">
import { reactive, ref, watch } from 'vue'
import { ElMessage, ElMessageBox } from 'element-plus'
import { Plus } from '@element-plus/icons-vue'
import { useProjectStore } from '@/stores/project'
import {
  addMember,
  removeMember,
  ROLE_LABELS,
  searchUsers,
  updateMemberRole,
  type UserBrief,
} from '@/api/members'
import type { ProjectRole } from '@/api/projects'

const store = useProjectStore()
const dialogVisible = ref(false)
const submitting = ref(false)

const form = reactive({
  user_id: null as number | null,
  role: 'dev' as ProjectRole,
})

const candidates = ref<UserBrief[]>([])
const searchLoading = ref(false)

async function loadCandidates(q?: string) {
  searchLoading.value = true
  try {
    const all = await searchUsers(q)
    const memberIds = new Set(store.members.map((m) => m.user_id))
    candidates.value = all.filter((u) => !memberIds.has(u.id))
  } finally {
    searchLoading.value = false
  }
}

function openDialog() {
  form.user_id = null
  form.role = 'dev'
  candidates.value = []
  dialogVisible.value = true
  loadCandidates()
}

async function onAdd() {
  if (!store.current || !form.user_id) return
  submitting.value = true
  try {
    await addMember(store.current.id, { user_id: form.user_id, role: form.role })
    ElMessage.success('已添加成员')
    dialogVisible.value = false
    await store.reloadMembers()
  } finally {
    submitting.value = false
  }
}

async function onRoleChange(userId: number, role: ProjectRole) {
  if (!store.current) return
  try {
    await updateMemberRole(store.current.id, userId, role)
    ElMessage.success('已更新角色')
    await store.reloadMembers()
  } catch {
    await store.reloadMembers()
  }
}

async function onRemove(userId: number, displayName: string) {
  if (!store.current) return
  await ElMessageBox.confirm(`确认移除成员「${displayName}」？`, '提示', { type: 'warning' })
  await removeMember(store.current.id, userId)
  ElMessage.success('已移除')
  await store.reloadMembers()
}

watch(
  () => store.members.length,
  () => {
    if (dialogVisible.value) loadCandidates()
  },
)

const ROLES: ProjectRole[] = ['owner', 'pm', 'dev', 'qa', 'po', 'guest']
</script>

<template>
  <div class="members">
    <div class="header">
      <h3>成员</h3>
      <el-button v-if="store.canManage" type="primary" :icon="Plus" @click="openDialog">
        添加成员
      </el-button>
    </div>

    <el-table :data="store.members" stripe class="table">
      <el-table-column label="成员" min-width="200">
        <template #default="{ row }">
          <div class="user">
            <el-avatar :size="32">{{ row.display_name.slice(0, 1) }}</el-avatar>
            <div>
              <div class="name">{{ row.display_name }}</div>
              <div class="text-muted">@{{ row.username }} · {{ row.email }}</div>
            </div>
          </div>
        </template>
      </el-table-column>
      <el-table-column label="角色" width="180">
        <template #default="{ row }">
          <el-select
            v-if="store.isOwner && row.role !== 'owner'"
            :model-value="row.role"
            size="small"
            style="width: 130px"
            @change="(v: string) => onRoleChange(row.user_id, v as ProjectRole)"
          >
            <el-option
              v-for="r in ROLES.filter((rr) => rr !== 'owner')"
              :key="r"
              :label="ROLE_LABELS[r]"
              :value="r"
            />
          </el-select>
          <el-tag v-else :type="row.role === 'owner' ? 'danger' : 'info'" size="small">
            {{ ROLE_LABELS[row.role as ProjectRole] }}
          </el-tag>
        </template>
      </el-table-column>
      <el-table-column label="加入时间" prop="joined_at" width="180">
        <template #default="{ row }">
          {{ new Date(row.joined_at).toLocaleString() }}
        </template>
      </el-table-column>
      <el-table-column label="操作" width="100" align="right">
        <template #default="{ row }">
          <el-button
            v-if="store.isOwner && row.role !== 'owner'"
            link
            type="danger"
            size="small"
            @click="onRemove(row.user_id, row.display_name)"
          >
            移除
          </el-button>
        </template>
      </el-table-column>
    </el-table>

    <el-dialog v-model="dialogVisible" title="添加成员" width="440px">
      <el-form label-position="top">
        <el-form-item label="选择用户">
          <el-select
            v-model="form.user_id"
            filterable
            remote
            :remote-method="loadCandidates"
            :loading="searchLoading"
            placeholder="搜索用户名 / 邮箱 / 显示名"
            style="width: 100%"
          >
            <el-option
              v-for="u in candidates"
              :key="u.id"
              :label="`${u.display_name} (@${u.username})`"
              :value="u.id"
            />
          </el-select>
        </el-form-item>
        <el-form-item label="角色">
          <el-select v-model="form.role" style="width: 100%">
            <el-option
              v-for="r in ROLES.filter((rr) => rr !== 'owner')"
              :key="r"
              :label="ROLE_LABELS[r]"
              :value="r"
            />
          </el-select>
        </el-form-item>
      </el-form>
      <template #footer>
        <el-button @click="dialogVisible = false">取消</el-button>
        <el-button type="primary" :loading="submitting" :disabled="!form.user_id" @click="onAdd">
          添加
        </el-button>
      </template>
    </el-dialog>
  </div>
</template>

<style scoped>
.members {
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.header {
  display: flex;
  justify-content: space-between;
  align-items: center;
}
.header h3 {
  margin: 0;
}
.user {
  display: flex;
  align-items: center;
  gap: 10px;
}
.user .name {
  font-weight: 500;
}
.table {
  background: var(--worksy-surface);
  border-radius: 8px;
}
</style>
