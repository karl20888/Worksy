<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { ElMessage, ElMessageBox } from 'element-plus'
import { Plus, Search, Refresh } from '@element-plus/icons-vue'
import { useProjectStore } from '@/stores/project'
import {
  deleteWorkItem,
  listWorkItems,
  PRIORITY_META,
  STATUS_META,
  STATUS_ORDER,
  TYPE_META,
  type ListWorkItemsQuery,
  type WorkItem,
  type WorkItemStatus,
  type WorkItemType,
} from '@/api/workItems'
import WorkItemDialog from '@/components/WorkItemDialog.vue'

const store = useProjectStore()
const loading = ref(false)
const items = ref<WorkItem[]>([])

const filter = reactive({
  type: '' as WorkItemType | '',
  status: '' as WorkItemStatus | '',
  iteration_id: null as number | null,
  assignee: '' as '' | 'me' | 'unassigned',
  q: '',
})

const dialogOpen = ref(false)
const editingId = ref<number | null>(null)

async function refresh() {
  if (!store.current) return
  loading.value = true
  try {
    const query: ListWorkItemsQuery = {}
    if (filter.type) query.type = filter.type
    if (filter.status) query.status = filter.status
    if (filter.iteration_id != null) query.iteration_id = filter.iteration_id
    if (filter.assignee) query.assignee = filter.assignee
    if (filter.q) query.q = filter.q
    items.value = await listWorkItems(store.current.id, query)
  } finally {
    loading.value = false
  }
}

onMounted(refresh)
watch(() => store.current?.id, refresh)

function openCreate() {
  editingId.value = null
  dialogOpen.value = true
}
function openEdit(it: WorkItem) {
  editingId.value = it.id
  dialogOpen.value = true
}

async function onDelete(it: WorkItem) {
  await ElMessageBox.confirm(`确认删除「${it.title}」？`, '提示', { type: 'warning' })
  await deleteWorkItem(it.id)
  ElMessage.success('已删除')
  await refresh()
}

const assigneeLabel = (id: number | null) => {
  if (id == null) return '未分配'
  return store.memberOf(id)?.display_name ?? `#${id}`
}

const iterationName = (id: number | null) => {
  if (id == null) return '—'
  return store.iterations.find((i) => i.id === id)?.name ?? `#${id}`
}
</script>

<template>
  <div class="work-items" v-loading="loading">
    <div class="toolbar">
      <el-input
        v-model="filter.q"
        :prefix-icon="Search"
        placeholder="搜索标题或编号"
        style="width: 220px"
        clearable
        @change="refresh"
      />
      <el-select v-model="filter.type" placeholder="全部类型" clearable style="width: 130px" @change="refresh">
        <el-option label="需求" value="requirement" />
        <el-option label="任务" value="task" />
        <el-option label="Bug" value="bug" />
      </el-select>
      <el-select v-model="filter.status" placeholder="全部状态" clearable style="width: 130px" @change="refresh">
        <el-option v-for="s in STATUS_ORDER" :key="s" :label="STATUS_META[s].label" :value="s" />
      </el-select>
      <el-select v-model="filter.iteration_id" placeholder="全部迭代" clearable style="width: 180px" @change="refresh">
        <el-option v-for="it in store.iterations" :key="it.id" :label="it.name" :value="it.id" />
      </el-select>
      <el-select v-model="filter.assignee" placeholder="全部经办人" clearable style="width: 130px" @change="refresh">
        <el-option label="我经办的" value="me" />
        <el-option label="未分配" value="unassigned" />
      </el-select>
      <el-button :icon="Refresh" @click="refresh">刷新</el-button>
      <div style="flex: 1" />
      <el-button type="primary" :icon="Plus" @click="openCreate">新建工作项</el-button>
    </div>

    <el-table :data="items" stripe class="table" @row-click="openEdit">
      <el-table-column label="编号" prop="key" width="100" />
      <el-table-column label="类型" width="80">
        <template #default="{ row }">
          <el-tag
            size="small"
            :style="{
              background: TYPE_META[row.type as WorkItemType].color + '22',
              color: TYPE_META[row.type as WorkItemType].color,
              border: 'none',
            }"
          >
            {{ TYPE_META[row.type as WorkItemType].label }}
          </el-tag>
        </template>
      </el-table-column>
      <el-table-column label="标题" prop="title" min-width="240" show-overflow-tooltip />
      <el-table-column label="状态" width="100">
        <template #default="{ row }">
          <el-tag
            :style="{
              background: STATUS_META[row.status as WorkItemStatus].bg,
              color: STATUS_META[row.status as WorkItemStatus].color,
              border: 'none',
            }"
            size="small"
          >
            {{ STATUS_META[row.status as WorkItemStatus].label }}
          </el-tag>
        </template>
      </el-table-column>
      <el-table-column label="优先级" width="90">
        <template #default="{ row }">
          <el-tag
            size="small"
            :color="PRIORITY_META[row.priority as 'p0'|'p1'|'p2'|'p3'].color"
            effect="dark"
            style="color: #fff"
          >
            {{ PRIORITY_META[row.priority as 'p0'|'p1'|'p2'|'p3'].label }}
          </el-tag>
        </template>
      </el-table-column>
      <el-table-column label="经办人" width="120">
        <template #default="{ row }">{{ assigneeLabel(row.assignee_id) }}</template>
      </el-table-column>
      <el-table-column label="迭代" width="140">
        <template #default="{ row }">
          <span class="text-muted">{{ iterationName(row.iteration_id) }}</span>
        </template>
      </el-table-column>
      <el-table-column label="截止" width="120" prop="due_date">
        <template #default="{ row }">{{ row.due_date ?? '—' }}</template>
      </el-table-column>
      <el-table-column label="操作" width="100" align="right">
        <template #default="{ row }">
          <el-button
            v-if="store.canManage"
            link
            type="danger"
            size="small"
            @click.stop="onDelete(row)"
          >
            删除
          </el-button>
        </template>
      </el-table-column>
    </el-table>

    <WorkItemDialog v-model="dialogOpen" :editing-id="editingId" @saved="refresh" />
  </div>
</template>

<style scoped>
.work-items {
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.toolbar {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
  align-items: center;
}
.table {
  background: var(--worksy-surface);
  border-radius: 8px;
  cursor: pointer;
}
</style>
