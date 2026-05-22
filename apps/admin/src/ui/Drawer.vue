<script setup lang="ts">
import { computed } from 'vue'
import {
  DialogRoot,
  DialogPortal,
  DialogOverlay,
  DialogContent,
  DialogTitle,
  VisuallyHidden,
} from 'reka-ui'
import { cn } from './cn'

const props = withDefaults(
  defineProps<{
    open: boolean
    /** 抽屉宽度，默认 760px；可传 '100%' 实现全屏 */
    size?: number | string
    /** a11y 用：屏幕阅读器的抽屉标题，可视为不可见 */
    title?: string
    /** 点击遮罩 / Esc 是否允许关闭 */
    dismissible?: boolean
  }>(),
  { size: 760, title: '抽屉', dismissible: true },
)

const emit = defineEmits<{
  (e: 'update:open', value: boolean): void
}>()

const sizeStyle = computed(() => {
  const w = typeof props.size === 'number' ? `${props.size}px` : props.size
  return { width: w, maxWidth: '100vw' }
})

function onUpdateOpen(v: boolean) {
  emit('update:open', v)
}

function onInteractOutside(e: Event) {
  if (!props.dismissible) e.preventDefault()
}
function onEscape(e: KeyboardEvent) {
  if (!props.dismissible) e.preventDefault()
}
</script>

<template>
  <DialogRoot :open="open" @update:open="onUpdateOpen">
    <DialogPortal>
      <DialogOverlay
        class="fixed inset-0 z-40 bg-black/40 backdrop-blur-[2px]
               data-[state=open]:animate-[fade-in_0.18s_ease-out]
               data-[state=closed]:animate-[fade-out_0.15s_ease-in]"
      />
      <DialogContent
        :class="
          cn(
            'fixed right-0 top-0 bottom-0 z-50 flex flex-col',
            'bg-[var(--color-surface)] border-l border-[var(--color-border)] shadow-[var(--shadow-lg)]',
            'data-[state=open]:animate-[drawer-in_0.22s_ease-out]',
            'data-[state=closed]:animate-[drawer-out_0.18s_ease-in]',
          )
        "
        :style="sizeStyle"
        :aria-describedby="undefined"
        @escape-key-down="onEscape"
        @pointer-down-outside="onInteractOutside"
        @interact-outside="onInteractOutside"
      >
        <!-- a11y 兜底：DialogContent 必须有 DialogTitle，视觉隐藏由 consumer 自渲染标题 -->
        <VisuallyHidden as-child>
          <DialogTitle>{{ title }}</DialogTitle>
        </VisuallyHidden>

        <slot />
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>

<style>
@keyframes drawer-in {
  from { transform: translateX(100%); }
  to   { transform: translateX(0); }
}
@keyframes drawer-out {
  from { transform: translateX(0); }
  to   { transform: translateX(100%); }
}
</style>
