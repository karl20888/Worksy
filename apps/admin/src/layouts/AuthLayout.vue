<script setup lang="ts"></script>

<template>
  <div class="auth-layout">
    <div class="auth-brand">
      <div class="logo">W</div>
      <div class="title">Worksy</div>
      <div class="subtitle">敏捷协作工作台</div>
    </div>
    <div class="auth-card">
      <router-view />
    </div>
    <div class="auth-footer text-muted">© Worksy · 让团队同频协作</div>
  </div>
</template>

<style scoped>
.auth-layout {
  min-height: 100vh;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 24px;
  background: radial-gradient(ellipse at top, #e6f1ff 0%, #f5f7fb 60%);
}
.auth-brand {
  text-align: center;
}
.logo {
  width: 56px;
  height: 56px;
  background: var(--worksy-primary);
  color: #fff;
  border-radius: 12px;
  font-weight: 700;
  font-size: 28px;
  margin: 0 auto 12px;
  display: flex;
  align-items: center;
  justify-content: center;
}
.title {
  font-size: 28px;
  font-weight: 700;
  letter-spacing: 1px;
}
.subtitle {
  color: var(--worksy-text-muted);
  margin-top: 4px;
}
.auth-card {
  width: 380px;
  background: var(--worksy-surface);
  border-radius: 12px;
  box-shadow: 0 4px 24px rgba(64, 158, 255, 0.08);
  padding: 32px 28px 24px;
}
.auth-footer {
  font-size: 12px;
}
</style>
