<script setup lang="ts">
import { computed } from 'vue'
import { Download, X } from 'lucide-vue-next'
import { UiDialog, UiButton } from '@/ui'
import FilePreview from './FilePreview.vue'

const props = defineProps<{
  modelValue: boolean
  attachmentId: number | null
  filename: string
  mime: string
  /** 显式下载链接，通常为 /api/attachments/:id/download */
  downloadUrl?: string
}>()

const emit = defineEmits<{
  (e: 'update:modelValue', v: boolean): void
}>()

const open = computed({
  get: () => props.modelValue,
  set: (v) => emit('update:modelValue', v),
})
</script>

<template>
  <UiDialog :open="open" :title="filename" :width="960" @update:open="open = $event">
    <div class="min-h-[400px] max-h-[70vh] overflow-auto">
      <FilePreview
        :attachment-id="attachmentId"
        :filename="filename"
        :mime="mime"
        :download-url="downloadUrl"
        :active="open"
      />
    </div>

    <template #footer>
      <UiButton variant="ghost" @click="open = false">
        <X :size="14" /> 关闭
      </UiButton>
      <UiButton v-if="downloadUrl" variant="primary" as="a" :href="downloadUrl" download>
        <Download :size="14" /> 下载
      </UiButton>
    </template>
  </UiDialog>
</template>
