<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { ElMessage } from 'element-plus'
import { Plus } from '@element-plus/icons-vue'
import draggable from 'vuedraggable'
import { useProjectStore } from '@/stores/project'
import {
  listWorkItems,
  updateWorkItem,
  PRIORITY_META,
  STATUS_META,
  STATUS_ORDER,
  TYPE_META,
  type WorkItem,
  type WorkItemStatus,
} from '@/api/workItems'
import WorkItemDialog from '@/components/WorkItemDialog.vue'

const store = useProjectStore()
const loading = ref(false)

// 按状态分组的可拖拽列表（draggable 直接绑定）
const columns = reactive<Record<WorkItemStatus, WorkItem[]>>({
  backlog: [],
  doing: [],
  reviewing: [],
  done: [],
})

const dialogOpen = ref(false)
const dialogColumn = ref<WorkItemStatus>('backlog')
const editingId = ref<number | null>(null)

async function refresh() {
  if (!store.current) return
  loading.value = true
  try {
    const all = await listWorkItems(store.current.id, {
      iteration_id: store.selectedIterationId ?? undefined,
    })
    for (const s of STATUS_ORDER) columns[s] = []
    for (const wi of all) columns[wi.status].push(wi)
  } finally {
    loading.value = false
  }
}

onMounted(refresh)
watch(() => store.selectedIterationId, refresh)
watch(() => store.current?.id, refresh)

interface DragEvent {
  added?: { element: WorkItem; newIndex: number }
  removed?: { element: WorkItem; oldIndex: number }
  moved?: { element: WorkItem; oldIndex: number; newIndex: number }
}

async function onColumnChange(status: WorkItemStatus, evt: DragEvent) {
  if (!evt.added) return
  const item = evt.added.element
  if (item.status === status) return
  // 乐观更新：本地已由 draggable 移动；服务端 PATCH
  try {
    const updated = await updateWorkItem(item.id, { status })
    // 更新本地数据
    const list = columns[status]
    const idx = list.findIndex((x) => x.id === item.id)
    if (idx >= 0) list[idx] = updated
  } catch {
    // 回滚 — 重新拉数据
    await refresh()
  }
}

function openCreate(status: WorkItemStatus) {
  dialogColumn.value = status
  editingId.value = null
  dialogOpen.value = true
}

function openEdit(item: WorkItem) {
  editingId.value = item.id
  dialogOpen.value = true
}

const iterationOptions = computed(() => [
  { id: null as number | null, name: '未排迭代 / 全部' },
  ...store.iterations.map((i) => ({ id: i.id, name: `${i.name} · ${i.start_date}` })),
])

function assigneeLabel(id: number | null) {
  if (id == null) return '未分配'
  return store.memberOf(id)?.display_name ?? `#${id}`
}
</script>

<template>
  <div class="board" v-loading="loading">
    <div class="toolbar">
      <el-select
        :model-value="store.selectedIterationId"
        placeholder="选择迭代"
        style="width: 260px"
        @update:model-value="(v: number | null) => (store.selectedIterationId = v)"
      >
        <el-option
          v-for="opt in iterationOptions"
          :key="String(opt.id)"
          :label="opt.name"
          :value="opt.id"
        />
      </el-select>
      <el-button :icon="Plus" @click="openCreate('backlog')">新建工作项</el-button>
    </div>

    <div class="columns">
      <div v-for="status in STATUS_ORDER" :key="status" class="col">
        <div
          class="col-head"
          :style="{ background: STATUS_META[status].bg, color: STATUS_META[status].color }"
        >
          <span class="lbl">{{ STATUS_META[status].label }}</span>
          <el-badge :value="columns[status].length" type="primary" />
          <el-button
            link
            size="small"
            :icon="Plus"
            class="add-btn"
            @click="openCreate(status)"
          />
        </div>
        <draggable
          :list="columns[status]"
          group="workitems"
          item-key="id"
          :animation="180"
          ghost-class="ghost"
          class="col-body"
          @change="(e: DragEvent) => onColumnChange(status, e)"
        >
          <template #item="{ element }">
            <div class="card" @click="openEdit(element)">
              <div class="card-head">
                <el-tag
                  size="small"
                  :style="{
                    background: TYPE_META[(element as WorkItem).type].color + '22',
                    color: TYPE_META[(element as WorkItem).type].color,
                    border: 'none',
                  }"
                >
                  {{ TYPE_META[(element as WorkItem).type].label }}
                </el-tag>
                <span class="key">{{ (element as WorkItem).key }}</span>
                <el-tag
                  size="small"
                  :color="PRIORITY_META[(element as WorkItem).priority].color"
                  effect="dark"
                  class="pri-tag"
                >
                  {{ PRIORITY_META[(element as WorkItem).priority].label }}
                </el-tag>
              </div>
              <div class="title">{{ (element as WorkItem).title }}</div>
              <div class="meta">
                <span class="text-muted">{{ assigneeLabel((element as WorkItem).assignee_id) }}</span>
                <span v-if="(element as WorkItem).due_date" class="text-muted">截 {{ (element as WorkItem).due_date }}</span>
              </div>
            </div>
          </template>
          <template #footer>
            <div v-if="columns[status].length === 0" class="empty">拖卡片到这里</div>
          </template>
        </draggable>
      </div>
    </div>

    <WorkItemDialog
      v-model="dialogOpen"
      :editing-id="editingId"
      :default-status="dialogColumn"
      :default-iteration-id="store.selectedIterationId"
      @saved="refresh"
    />
  </div>
</template>

<style scoped>
.board {
  display: flex;
  flex-direction: column;
  gap: 12px;
  min-height: 60vh;
}
.toolbar {
  display: flex;
  justify-content: space-between;
  align-items: center;
}
.columns {
  display: grid;
  grid-template-columns: repeat(4, 1fr);
  gap: 12px;
  flex: 1;
}
.col {
  background: #fafbfc;
  border-radius: 8px;
  display: flex;
  flex-direction: column;
  min-height: 50vh;
  border: 1px solid var(--worksy-border);
}
.col-head {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 12px;
  border-radius: 8px 8px 0 0;
  font-weight: 600;
}
.lbl {
  flex-shrink: 0;
}
.add-btn {
  margin-left: auto;
  color: inherit !important;
}
.col-body {
  flex: 1;
  padding: 8px;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-height: 40vh;
}
.card {
  background: #fff;
  border-radius: 6px;
  padding: 10px;
  border: 1px solid var(--worksy-border);
  cursor: pointer;
  transition: box-shadow 0.15s, transform 0.15s;
}
.card:hover {
  box-shadow: 0 4px 12px rgba(0, 0, 0, 0.06);
  transform: translateY(-1px);
}
.card-head {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-bottom: 6px;
}
.key {
  font-size: 12px;
  color: var(--worksy-text-muted);
  font-family: 'SFMono-Regular', Consolas, monospace;
}
.pri-tag {
  margin-left: auto;
  color: #fff !important;
}
.title {
  font-size: 14px;
  font-weight: 500;
  line-height: 1.4;
  margin-bottom: 6px;
}
.meta {
  display: flex;
  justify-content: space-between;
  font-size: 12px;
}
.empty {
  text-align: center;
  color: var(--worksy-text-muted);
  padding: 24px;
  font-size: 13px;
  border: 1px dashed var(--worksy-border);
  border-radius: 6px;
  margin-top: 4px;
}
.ghost {
  opacity: 0.4;
}
</style>
