<script setup lang="ts">
import { UiDialog } from '@/ui'

const props = defineProps<{ modelValue: boolean }>()
const emit = defineEmits<{
  (e: 'update:modelValue', v: boolean): void
}>()

const openProxy = {
  get: () => props.modelValue,
  set: (v: boolean) => emit('update:modelValue', v),
}

interface Shortcut {
  keys: string[]
  desc: string
}

interface Group {
  title: string
  emoji: string
  items: Shortcut[]
}

const GROUPS: Group[] = [
  {
    title: '全局',
    emoji: '🌐',
    items: [
      { keys: ['⌘', 'K'], desc: '打开全局搜索' },
      { keys: ['/'], desc: '同上（无输入框聚焦时）' },
      { keys: ['?'], desc: '显示快捷键帮助（就是这里）' },
      { keys: ['Esc'], desc: '关闭弹窗 / 浮层' },
    ],
  },
  {
    title: '项目内',
    emoji: '📋',
    items: [
      { keys: ['g', 'o'], desc: '跳到概览' },
      { keys: ['g', 'b'], desc: '跳到看板' },
      { keys: ['g', 'l'], desc: '跳到列表' },
      { keys: ['g', 'i'], desc: '跳到迭代' },
      { keys: ['g', 'g'], desc: '跳到甘特' },
      { keys: ['g', 'd'], desc: '跳到文档' },
      { keys: ['g', 'm'], desc: '跳到成员' },
      { keys: ['g', 'a'], desc: '跳到动态' },
    ],
  },
  {
    title: '看板',
    emoji: '🗂',
    items: [{ keys: ['c'], desc: '新建工作项（到 backlog 列）' }],
  },
  {
    title: '评论 / 表单',
    emoji: '💬',
    items: [
      { keys: ['@'], desc: '触发成员自动完成' },
      { keys: ['⌘', '↵'], desc: '快速发表评论' },
      { keys: ['↑', '↓'], desc: '在下拉列表中选择' },
      { keys: ['↵', 'Tab'], desc: '确认选中' },
    ],
  },
]
</script>

<template>
  <UiDialog
    :open="openProxy.get()"
    :width="720"
    title="⌨️ 键盘快捷键"
    @update:open="openProxy.set"
  >
    <div class="grid grid-cols-2 gap-[18px]">
      <div v-for="g in GROUPS" :key="g.title" class="flex flex-col gap-2">
        <div
          class="flex items-center gap-1.5 text-xs font-bold tracking-[1px] uppercase
                 text-[var(--color-text-faint)] pb-1 border-b border-[var(--color-border)]"
        >
          <span class="text-sm">{{ g.emoji }}</span>
          <span>{{ g.title }}</span>
        </div>
        <div class="flex flex-col gap-1.5">
          <div v-for="(it, i) in g.items" :key="i" class="flex items-center gap-3 py-1.5">
            <div class="inline-flex items-center shrink-0 min-w-[88px]">
              <template v-for="(k, j) in it.keys" :key="j">
                <span class="kbd font-semibold">{{ k }}</span>
                <span v-if="j < it.keys.length - 1" class="mx-1 text-[var(--color-text-faint)] text-[11px]">+</span>
              </template>
            </div>
            <span class="text-[13px] text-[var(--color-text)]">{{ it.desc }}</span>
          </div>
        </div>
      </div>
    </div>

    <template #footer>
      <div class="flex-1 text-center text-xs text-[var(--color-text-faint)]">
        提示：按 <span class="kbd">?</span> 随时打开此面板
      </div>
    </template>
  </UiDialog>
</template>
