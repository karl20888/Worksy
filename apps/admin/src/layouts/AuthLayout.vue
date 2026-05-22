<script setup lang="ts">
import ThemeToggle from '@/components/ThemeToggle.vue'
</script>

<template>
  <div class="relative min-h-screen flex items-center justify-center overflow-hidden bg-[var(--color-bg)]">
    <!-- 装饰背景：极光 + 三团模糊圆斑 -->
    <div class="absolute inset-0 pointer-events-none aurora" />
    <div
      class="absolute w-[320px] h-[320px] rounded-full blur-[60px] opacity-40 pointer-events-none"
      style="background: linear-gradient(135deg, #6c5ce7, #4f7df3); top: -80px; left: -80px;"
    />
    <div
      class="absolute w-[280px] h-[280px] rounded-full blur-[60px] opacity-40 pointer-events-none"
      style="background: linear-gradient(135deg, #10b981, #06b6d4); bottom: -60px; right: -40px;"
    />
    <div
      class="absolute w-[220px] h-[220px] rounded-full blur-[60px] pointer-events-none"
      style="background: linear-gradient(135deg, #f59e0b, #ef4444); bottom: 30%; left: 30%; opacity: 0.18;"
    />

    <!-- 右上角主题切换 -->
    <div class="absolute top-5 right-6 z-10">
      <ThemeToggle />
    </div>

    <!-- 内容 -->
    <div class="relative z-[1] flex flex-col items-center gap-6">
      <div class="flex items-center gap-3.5">
        <div
          class="w-14 h-14 rounded-[14px] flex items-center justify-center text-white font-extrabold text-[28px] shadow-[0_8px_24px_rgba(79,125,243,0.35)]"
          style="background: linear-gradient(135deg, #4f7df3, #6c5ce7);"
        >
          W
        </div>
        <div class="text-left">
          <div
            class="text-[28px] font-extrabold tracking-wider bg-clip-text text-transparent"
            style="background-image: linear-gradient(135deg, #4f7df3, #6c5ce7);"
          >
            Worksy
          </div>
          <div class="text-[13px] text-[var(--color-text-muted)] mt-0.5">
            让团队同频协作 · 把进度握在手里
          </div>
        </div>
      </div>

      <div
        class="w-[380px] rounded-xl p-[28px] pt-8 pb-6 backdrop-blur-[8px]
               bg-[var(--color-surface)] border border-[var(--color-border)] shadow-[var(--shadow-lg)]"
      >
        <router-view />
      </div>

      <div class="text-xs text-[var(--color-text-muted)]">© Worksy · 敏捷协作工作台</div>
    </div>
  </div>
</template>

<style scoped>
.aurora {
  background:
    radial-gradient(circle at 18% 22%, rgba(108, 92, 231, 0.22) 0%, transparent 35%),
    radial-gradient(circle at 82% 28%, rgba(79, 125, 243, 0.18) 0%, transparent 38%),
    radial-gradient(circle at 70% 85%, rgba(16, 185, 129, 0.14) 0%, transparent 40%);
}
:global(html.dark) .aurora {
  background:
    radial-gradient(circle at 18% 22%, rgba(108, 92, 231, 0.30) 0%, transparent 35%),
    radial-gradient(circle at 82% 28%, rgba(79, 125, 243, 0.25) 0%, transparent 38%),
    radial-gradient(circle at 70% 85%, rgba(16, 185, 129, 0.18) 0%, transparent 40%);
}
</style>
