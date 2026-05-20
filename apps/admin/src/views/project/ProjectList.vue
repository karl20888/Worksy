<script setup lang="ts">
import { onMounted, reactive, ref } from 'vue'
import { useRouter } from 'vue-router'
import type { FormInstance, FormRules } from 'element-plus'
import { ElMessage, ElMessageBox } from 'element-plus'
import { Plus } from '@element-plus/icons-vue'
import {
  createProject,
  deleteProject,
  listProjects,
  type Project,
} from '@/api/projects'
import { ROLE_LABELS } from '@/api/members'

const router = useRouter()
const projects = ref<Project[]>([])
const loading = ref(false)
const dialogVisible = ref(false)
const submitting = ref(false)

const form = reactive({
  key: '',
  name: '',
  description: '',
})
const formRef = ref<FormInstance>()

const rules: FormRules = {
  key: [
    { required: true, message: '请输入项目 key', trigger: 'blur' },
    {
      validator: (_r, val, cb) =>
        /^[A-Z]{2,6}$/.test(val) ? cb() : cb(new Error('2-6 位大写字母')),
      trigger: 'blur',
    },
  ],
  name: [
    { required: true, message: '请输入项目名称', trigger: 'blur' },
    { max: 100, message: '不超过 100 字', trigger: 'blur' },
  ],
}

async function refresh() {
  loading.value = true
  try {
    projects.value = await listProjects()
  } finally {
    loading.value = false
  }
}

onMounted(refresh)

function openDialog() {
  form.key = ''
  form.name = ''
  form.description = ''
  dialogVisible.value = true
}

async function onSubmit() {
  if (!formRef.value) return
  const valid = await formRef.value.validate().catch(() => false)
  if (!valid) return
  submitting.value = true
  try {
    const proj = await createProject({
      key: form.key,
      name: form.name,
      description: form.description || undefined,
    })
    ElMessage.success(`项目 ${proj.key} 已创建`)
    dialogVisible.value = false
    await refresh()
  } finally {
    submitting.value = false
  }
}

function goProject(p: Project) {
  router.push({ name: 'project-overview', params: { id: p.id } })
}

async function onArchive(p: Project, ev: Event) {
  ev.stopPropagation()
  await ElMessageBox.confirm(`确定归档项目「${p.name}」？`, '提示', { type: 'warning' })
  await deleteProject(p.id)
  ElMessage.success('已归档')
  await refresh()
}
</script>

<template>
  <div class="project-list">
    <div class="header">
      <h2>项目</h2>
      <el-button type="primary" :icon="Plus" @click="openDialog">新建项目</el-button>
    </div>

    <el-empty v-if="!loading && projects.length === 0" description="还没有项目，从右上角创建一个吧" />

    <div v-loading="loading" class="grid">
      <el-card
        v-for="p in projects"
        :key="p.id"
        shadow="hover"
        class="project-card"
        @click="goProject(p)"
      >
        <div class="card-head">
          <el-tag size="default" class="key-tag">{{ p.key }}</el-tag>
          <el-tag v-if="p.my_role" size="small" type="info">
            {{ ROLE_LABELS[p.my_role] }}
          </el-tag>
          <el-tag v-if="p.status === 'archived'" size="small" type="warning">已归档</el-tag>
        </div>
        <div class="name">{{ p.name }}</div>
        <div class="desc text-muted">{{ p.description || '（无描述）' }}</div>
        <div class="footer">
          <span class="text-muted updated">更新于 {{ new Date(p.updated_at).toLocaleString() }}</span>
          <el-button
            v-if="p.my_role === 'owner'"
            link
            type="danger"
            size="small"
            @click="onArchive(p, $event)"
          >
            归档
          </el-button>
        </div>
      </el-card>
    </div>

    <el-dialog v-model="dialogVisible" title="新建项目" width="480px" @closed="formRef?.resetFields()">
      <el-form ref="formRef" :model="form" :rules="rules" label-position="top">
        <el-form-item label="项目 Key（工作项编号前缀，如 WEB → WEB-1）" prop="key">
          <el-input
            v-model="form.key"
            placeholder="2-6 位大写字母"
            maxlength="6"
            @input="(v: string) => (form.key = v.toUpperCase())"
          />
        </el-form-item>
        <el-form-item label="项目名称" prop="name">
          <el-input v-model="form.name" placeholder="给项目起个名字" />
        </el-form-item>
        <el-form-item label="描述（可选）">
          <el-input v-model="form.description" type="textarea" :rows="3" maxlength="2000" />
        </el-form-item>
      </el-form>
      <template #footer>
        <el-button @click="dialogVisible = false">取消</el-button>
        <el-button type="primary" :loading="submitting" @click="onSubmit">创建</el-button>
      </template>
    </el-dialog>
  </div>
</template>

<style scoped>
.project-list {
  display: flex;
  flex-direction: column;
  gap: 16px;
}
.header {
  display: flex;
  justify-content: space-between;
  align-items: center;
}
.header h2 {
  margin: 0;
  font-size: 20px;
}
.grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(280px, 1fr));
  gap: 16px;
}
.project-card {
  cursor: pointer;
  transition: transform 0.15s;
}
.project-card:hover {
  transform: translateY(-2px);
}
.card-head {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-bottom: 10px;
}
.key-tag {
  font-weight: 700;
}
.name {
  font-size: 16px;
  font-weight: 600;
  margin-bottom: 6px;
}
.desc {
  font-size: 13px;
  height: 38px;
  overflow: hidden;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
}
.footer {
  display: flex;
  justify-content: space-between;
  align-items: center;
  margin-top: 12px;
}
.updated {
  font-size: 12px;
}
</style>
