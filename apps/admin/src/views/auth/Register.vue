<script setup lang="ts">
import { reactive, ref } from 'vue'
import { useRouter } from 'vue-router'
import type { FormInstance, FormRules } from 'element-plus'
import { ElMessage } from 'element-plus'
import { useAuthStore } from '@/stores/auth'

const router = useRouter()
const auth = useAuthStore()

const form = reactive({
  username: '',
  email: '',
  display_name: '',
  password: '',
})

const formRef = ref<FormInstance>()
const submitting = ref(false)

const rules: FormRules = {
  username: [
    { required: true, message: '请输入用户名', trigger: 'blur' },
    { min: 3, max: 32, message: '长度 3-32 字符', trigger: 'blur' },
  ],
  email: [
    { required: true, message: '请输入邮箱', trigger: 'blur' },
    { type: 'email', message: '邮箱格式不正确', trigger: 'blur' },
  ],
  display_name: [{ required: true, message: '请输入显示名', trigger: 'blur' }],
  password: [
    { required: true, message: '请输入密码', trigger: 'blur' },
    { min: 6, max: 64, message: '密码长度 6-64', trigger: 'blur' },
  ],
}

async function onSubmit() {
  if (!formRef.value) return
  const valid = await formRef.value.validate().catch(() => false)
  if (!valid) return

  submitting.value = true
  try {
    const user = await auth.register({
      username: form.username,
      email: form.email,
      display_name: form.display_name,
      password: form.password,
    })
    ElMessage.success(`注册成功，欢迎 ${user.display_name}`)
    await router.replace('/')
  } finally {
    submitting.value = false
  }
}
</script>

<template>
  <div class="register-form">
    <h2>注册新账号</h2>
    <el-alert
      type="info"
      :closable="false"
      title="首位注册的账号将自动成为系统管理员"
      style="margin-bottom: 16px"
    />
    <el-form ref="formRef" :model="form" :rules="rules" label-position="top" @submit.prevent="onSubmit">
      <el-form-item label="用户名" prop="username">
        <el-input v-model="form.username" placeholder="3-32 字符" autocomplete="username" />
      </el-form-item>
      <el-form-item label="邮箱" prop="email">
        <el-input v-model="form.email" placeholder="you@example.com" autocomplete="email" />
      </el-form-item>
      <el-form-item label="显示名" prop="display_name">
        <el-input v-model="form.display_name" placeholder="队友看到的名字" />
      </el-form-item>
      <el-form-item label="密码" prop="password">
        <el-input
          v-model="form.password"
          type="password"
          show-password
          placeholder="6-64 字符"
          autocomplete="new-password"
        />
      </el-form-item>
      <el-button type="primary" :loading="submitting" native-type="submit" class="submit" @click="onSubmit">
        注册
      </el-button>
    </el-form>
    <div class="footer text-muted">
      已有账号？
      <router-link to="/auth/login">去登录</router-link>
    </div>
  </div>
</template>

<style scoped>
.register-form h2 {
  margin-top: 0;
  margin-bottom: 12px;
  text-align: center;
}
.submit {
  width: 100%;
  margin-top: 8px;
}
.footer {
  margin-top: 16px;
  font-size: 13px;
  text-align: center;
}
</style>
