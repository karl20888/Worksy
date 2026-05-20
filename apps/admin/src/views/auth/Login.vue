<script setup lang="ts">
import { reactive, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import type { FormInstance, FormRules } from 'element-plus'
import { ElMessage } from 'element-plus'
import { useAuthStore } from '@/stores/auth'

const route = useRoute()
const router = useRouter()
const auth = useAuthStore()

const form = reactive({
  account: '',
  password: '',
})

const formRef = ref<FormInstance>()
const submitting = ref(false)

const rules: FormRules = {
  account: [{ required: true, message: '请输入用户名或邮箱', trigger: 'blur' }],
  password: [{ required: true, message: '请输入密码', trigger: 'blur' }],
}

async function onSubmit() {
  if (!formRef.value) return
  const valid = await formRef.value.validate().catch(() => false)
  if (!valid) return

  submitting.value = true
  try {
    const user = await auth.login({ account: form.account, password: form.password })
    ElMessage.success(`欢迎回来，${user.display_name}`)
    const redirect = (route.query.redirect as string) || '/'
    await router.replace(redirect)
  } finally {
    submitting.value = false
  }
}
</script>

<template>
  <div class="login-form">
    <h2>登录</h2>
    <el-form ref="formRef" :model="form" :rules="rules" label-position="top" @submit.prevent="onSubmit">
      <el-form-item label="账号" prop="account">
        <el-input v-model="form.account" placeholder="用户名或邮箱" autocomplete="username" />
      </el-form-item>
      <el-form-item label="密码" prop="password">
        <el-input
          v-model="form.password"
          type="password"
          show-password
          placeholder="至少 6 位"
          autocomplete="current-password"
        />
      </el-form-item>
      <el-button type="primary" :loading="submitting" native-type="submit" class="submit" @click="onSubmit">
        登录
      </el-button>
    </el-form>
    <div class="footer text-muted">
      还没有账号？
      <router-link to="/auth/register">立即注册</router-link>
    </div>
  </div>
</template>

<style scoped>
.login-form h2 {
  margin-top: 0;
  margin-bottom: 20px;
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
