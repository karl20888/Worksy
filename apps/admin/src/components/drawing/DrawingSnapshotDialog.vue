<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { toast, UiButton, UiDialog, UiTextarea } from '@/ui'
import { snapshotDrawing } from '@/api/drawings'

const props = defineProps<{
  modelValue: boolean
  drawingId: number | null
}>()
const emit = defineEmits<{
  (e: 'update:modelValue', v: boolean): void
  (e: 'snapped'): void
}>()

const openProxy = computed({
  get: () => props.modelValue,
  set: (v) => emit('update:modelValue', v),
})
const note = ref('')
const saving = ref(false)

watch(
  () => props.modelValue,
  (o) => {
    if (o) note.value = ''
  },
)

async function onSnap() {
  if (!props.drawingId) return
  saving.value = true
  try {
    await snapshotDrawing(props.drawingId, note.value.trim() || undefined)
    toast.success('已生成快照')
    emit('snapped')
    openProxy.value = false
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <UiDialog v-model:open="openProxy" :width="480" title="保存版本快照">
    <div class="space-y-3">
      <UiTextarea v-model="note" :rows="3" placeholder="为这个版本写点备注（可选）" />
    </div>
    <template #footer>
      <UiButton variant="secondary" @click="openProxy = false">取消</UiButton>
      <UiButton variant="primary" :loading="saving" @click="onSnap">保存快照</UiButton>
    </template>
  </UiDialog>
</template>
