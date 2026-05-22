<script setup lang="ts">
import { MdEditor } from 'md-editor-v3'
import 'md-editor-v3/lib/style.css'
import { ensureMdConfig } from './md-config'

ensureMdConfig()

defineProps<{
  modelValue?: string
  language?: string
  preview?: boolean
}>()

defineEmits<{
  (e: 'update:modelValue', v: string): void
}>()
</script>

<template>
  <MdEditor
    :model-value="modelValue ?? ''"
    :language="language ?? 'zh-CN'"
    :preview="preview ?? false"
    style="flex: 1; min-height: 0"
    @update:model-value="$emit('update:modelValue', $event)"
  />
</template>
