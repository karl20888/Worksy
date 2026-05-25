<script setup lang="ts">
import { computed } from 'vue'
import {
  DialogRoot,
  DialogPortal,
  DialogOverlay,
  DialogContent,
  DialogTitle,
  DialogDescription,
  DialogClose,
  VisuallyHidden,
} from 'reka-ui'
import { X } from 'lucide-vue-next'
import { cn } from './cn'

const props = withDefaults(
  defineProps<{
    open: boolean
    title?: string
    description?: string
    /** 内容最大宽度，默认 480px */
    width?: number | string
    /** 隐藏右上角关闭按钮 */
    hideClose?: boolean
    /** 点击遮罩 / Esc 是否允许关闭 */
    dismissible?: boolean
    /** 叠在已有 Drawer / Dialog 之上时设为 true（PromptHost / ConfirmHost 默认就用） */
    topLevel?: boolean
  }>(),
  { width: 480, hideClose: false, dismissible: true, topLevel: false },
)

const emit = defineEmits<{
  (e: 'update:open', value: boolean): void
}>()

const widthStyle = computed(() => {
  const w = typeof props.width === 'number' ? `${props.width}px` : props.width
  return { width: w, maxWidth: 'calc(100vw - 32px)' }
})

const hasVisibleHeader = computed(() => !!props.title || !!props.description)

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
        :class="
          cn(
            'fixed inset-0 bg-black/40 backdrop-blur-[2px]',
            topLevel ? 'z-[60]' : 'z-40',
            'data-[state=open]:animate-[fade-in_0.18s_ease-out]',
            'data-[state=closed]:animate-[fade-out_0.15s_ease-in]',
          )
        "
      />
      <DialogContent
        :class="
          cn(
            'fixed left-1/2 top-1/2 -translate-x-1/2 -translate-y-1/2',
            topLevel ? 'z-[70]' : 'z-50',
            'rounded-xl border border-[var(--color-border)] bg-[var(--color-surface)] shadow-[var(--shadow-lg)]',
            'flex flex-col max-h-[calc(100vh-48px)]',
            'data-[state=open]:animate-[dialog-in_0.18s_ease-out]',
            'data-[state=closed]:animate-[dialog-out_0.15s_ease-in]',
          )
        "
        :style="widthStyle"
        :aria-describedby="description ? undefined : ''"
        @escape-key-down="onEscape"
        @pointer-down-outside="onInteractOutside"
        @interact-outside="onInteractOutside"
      >
        <!-- a11y 兜底：DialogContent 必须有 DialogTitle，没标题时视觉隐藏 -->
        <VisuallyHidden v-if="!hasVisibleHeader" as-child>
          <DialogTitle>对话框</DialogTitle>
        </VisuallyHidden>

        <header
          v-if="hasVisibleHeader || $slots.header"
          class="flex items-start gap-3 px-5 pt-5 pb-3 border-b border-[var(--color-border)]"
        >
          <div class="flex-1 min-w-0">
            <slot name="header">
              <DialogTitle class="text-[15px] font-semibold text-[var(--color-text)]">
                {{ title }}
              </DialogTitle>
              <DialogDescription
                v-if="description"
                class="text-xs text-[var(--color-text-muted)] mt-1"
              >
                {{ description }}
              </DialogDescription>
            </slot>
          </div>
          <DialogClose
            v-if="!hideClose"
            class="shrink-0 inline-flex items-center justify-center w-7 h-7 rounded-md
                   text-[var(--color-text-muted)] hover:bg-[var(--color-surface-soft)] hover:text-[var(--color-text)]
                   transition-colors cursor-pointer outline-none focus-visible:ring-2 focus-visible:ring-[var(--color-primary)]"
            aria-label="关闭"
          >
            <X :size="16" />
          </DialogClose>
        </header>

        <div class="flex-1 overflow-y-auto px-5 py-4">
          <slot />
        </div>

        <footer
          v-if="$slots.footer"
          class="flex items-center justify-end gap-2 px-5 py-3 border-t border-[var(--color-border)] bg-[var(--color-surface-soft)] rounded-b-xl"
        >
          <slot name="footer" />
        </footer>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>

<style>
@keyframes fade-in {
  from { opacity: 0; }
  to   { opacity: 1; }
}
@keyframes fade-out {
  from { opacity: 1; }
  to   { opacity: 0; }
}
@keyframes dialog-in {
  from { opacity: 0; scale: 0.96; }
  to   { opacity: 1; scale: 1; }
}
@keyframes dialog-out {
  from { opacity: 1; scale: 1; }
  to   { opacity: 0; scale: 0.96; }
}
</style>
