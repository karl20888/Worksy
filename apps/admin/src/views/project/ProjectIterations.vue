<script setup lang="ts">
import { reactive, ref } from 'vue'
import type { FormInstance, FormRules } from 'element-plus'
import { ElMessage, ElMessageBox } from 'element-plus'
import { Plus } from '@element-plus/icons-vue'
import { useProjectStore } from '@/stores/project'
import {
  createIteration,
  deleteIteration,
  updateIteration,
  type Iteration,
  type IterationStatus,
} from '@/api/iterations'

const store = useProjectStore()
const dialogVisible = ref(false)
const submitting = ref(false)
const editingId = ref<number | null>(null)
const formRef = ref<FormInstance>()

const form = reactive({
  name: '',
  goal: '',
  start_date: '',
  end_date: '',
  status: 'planned' as IterationStatus,
})

const rules: FormRules = {
  name: [{ required: true, message: '请输入迭代名称', trigger: 'blur' }],
  start_date: [{ required: true, message: '请选择开始日期', trigger: 'change' }],
  end_date: [{ required: true, message: '请选择结束日期', trigger: 'change' }],
}

function openCreate() {
  editingId.value = null
  form.name = ''
  form.goal = ''
  form.start_date = ''
  form.end_date = ''
  form.status = 'planned'
  dialogVisible.value = true
}

function openEdit(it: Iteration) {
  editingId.value = it.id
  form.name = it.name
  form.goal = it.goal ?? ''
  form.start_date = it.start_date
  form.end_date = it.end_date
  form.status = it.status
  dialogVisible.value = true
}

async function onSubmit() {
  if (!formRef.value || !store.current) return
  const valid = await formRef.value.validate().catch(() => false)
  if (!valid) return
  submitting.value = true
  try {
    if (editingId.value == null) {
      await createIteration(store.current.id, {
        name: form.name,
        goal: form.goal || undefined,
        start_date: form.start_date,
        end_date: form.end_date,
      })
      ElMessage.success('迭代已创建')
    } else {
      await updateIteration(editingId.value, {
        name: form.name,
        goal: form.goal || undefined,
        start_date: form.start_date,
        end_date: form.end_date,
        status: form.status,
      })
      ElMessage.success('已保存')
    }
    dialogVisible.value = false
    await store.reloadIterations()
  } finally {
    submitting.value = false
  }
}

async function onDelete(it: Iteration) {
  await ElMessageBox.confirm(`确认删除迭代「${it.name}」？`, '提示', { type: 'warning' })
  await deleteIteration(it.id)
  ElMessage.success('已删除')
  await store.reloadIterations()
}

const STATUS_LABEL: Record<IterationStatus, { label: string; tag: 'info' | 'primary' | 'success' }> = {
  planned: { label: '规划中', tag: 'info' },
  active: { label: '进行中', tag: 'primary' },
  closed: { label: '已完结', tag: 'success' },
}
</script>

<template>
  <div class="iterations">
    <div class="header">
      <h3>迭代</h3>
      <el-button v-if="store.canManage" type="primary" :icon="Plus" @click="openCreate">新建迭代</el-button>
    </div>

    <el-empty v-if="store.iterations.length === 0" description="还没有迭代" />

    <el-table v-else :data="store.iterations" stripe class="table">
      <el-table-column label="名称" prop="name" min-width="160">
        <template #default="{ row }">
          <span class="iter-name">{{ row.name }}</span>
        </template>
      </el-table-column>
      <el-table-column label="目标" prop="goal" min-width="200">
        <template #default="{ row }">
          <span class="text-muted">{{ row.goal || '—' }}</span>
        </template>
      </el-table-column>
      <el-table-column label="开始" prop="start_date" width="130" />
      <el-table-column label="结束" prop="end_date" width="130" />
      <el-table-column label="状态" prop="status" width="100">
        <template #default="{ row }">
          <el-tag :type="STATUS_LABEL[row.status as IterationStatus].tag" size="small">
            {{ STATUS_LABEL[row.status as IterationStatus].label }}
          </el-tag>
        </template>
      </el-table-column>
      <el-table-column label="操作" width="160" align="right">
        <template #default="{ row }">
          <el-button v-if="store.canManage" link size="small" @click="openEdit(row)">编辑</el-button>
          <el-button
            v-if="store.canManage"
            link
            size="small"
            type="danger"
            @click="onDelete(row)"
          >
            删除
          </el-button>
        </template>
      </el-table-column>
    </el-table>

    <el-dialog
      v-model="dialogVisible"
      :title="editingId == null ? '新建迭代' : '编辑迭代'"
      width="500px"
      @closed="formRef?.resetFields()"
    >
      <el-form ref="formRef" :model="form" :rules="rules" label-position="top">
        <el-form-item label="名称" prop="name">
          <el-input v-model="form.name" placeholder="Sprint-1 / Q1-第一轮 ..." />
        </el-form-item>
        <el-form-item label="目标（可选）">
          <el-input v-model="form.goal" type="textarea" :rows="2" maxlength="500" />
        </el-form-item>
        <el-form-item label="开始日期" prop="start_date">
          <el-date-picker
            v-model="form.start_date"
            type="date"
            value-format="YYYY-MM-DD"
            placeholder="选择日期"
            style="width: 100%"
          />
        </el-form-item>
        <el-form-item label="结束日期" prop="end_date">
          <el-date-picker
            v-model="form.end_date"
            type="date"
            value-format="YYYY-MM-DD"
            placeholder="选择日期"
            style="width: 100%"
          />
        </el-form-item>
        <el-form-item v-if="editingId != null" label="状态">
          <el-select v-model="form.status" style="width: 100%">
            <el-option label="规划中" value="planned" />
            <el-option label="进行中" value="active" />
            <el-option label="已完结" value="closed" />
          </el-select>
        </el-form-item>
      </el-form>
      <template #footer>
        <el-button @click="dialogVisible = false">取消</el-button>
        <el-button type="primary" :loading="submitting" @click="onSubmit">
          {{ editingId == null ? '创建' : '保存' }}
        </el-button>
      </template>
    </el-dialog>
  </div>
</template>

<style scoped>
.iterations {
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
.iter-name {
  font-weight: 600;
}
.table {
  background: var(--worksy-surface);
  border-radius: 8px;
}
</style>
