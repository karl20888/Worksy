<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue'
import { toast, UiButton, UiDialog, UiInput } from '@/ui'
import { createDesign, updateDesign, getDesign, type DesignDetail } from '@/api/designs'

const props = defineProps<{
  modelValue: boolean
  projectId: number
  editingId?: number | null
}>()
const emit = defineEmits<{
  (e: 'update:modelValue', v: boolean): void
  (e: 'saved', d: DesignDetail): void
}>()

const openProxy = computed({
  get: () => props.modelValue,
  set: (v) => emit('update:modelValue', v),
})

const form = reactive({ title: '' })
const saving = ref(false)
const loading = ref(false)

const isEdit = computed(() => props.editingId != null)

watch(
  () => [props.modelValue, props.editingId] as const,
  async ([opened, id]) => {
    if (!opened) return
    if (id != null) {
      loading.value = true
      try {
        const d = await getDesign(id as number)
        form.title = d.title
      } finally {
        loading.value = false
      }
    } else {
      form.title = ''
    }
  },
)

async function onSave() {
  if (!form.title.trim()) {
    toast.error('标题不能为空')
    return
  }
  saving.value = true
  try {
    const d = props.editingId
      ? await updateDesign(props.editingId, { title: form.title.trim() })
      : await createDesign(props.projectId, { title: form.title.trim() })
    toast.success(props.editingId ? '已重命名' : '已创建')
    emit('saved', d)
    openProxy.value = false
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <UiDialog v-model:open="openProxy" :width="480" :title="isEdit ? '重命名设计' : '新建设计'">
    <div class="space-y-3">
      <div>
        <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
          设计标题 <span class="text-[var(--color-danger)]">*</span>
        </label>
        <UiInput
          v-model="form.title"
          placeholder="例如:登录页高保真设计稿"
          :disabled="loading"
          @keydown.enter="onSave"
        />
      </div>
    </div>
    <template #footer>
      <UiButton variant="secondary" @click="openProxy = false">取消</UiButton>
      <UiButton variant="primary" :loading="saving" @click="onSave">
        {{ isEdit ? '保存' : '创建' }}
      </UiButton>
    </template>
  </UiDialog>
</template>
