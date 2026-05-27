<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { Image as ImageIcon, Plus, X } from 'lucide-vue-next'
import { toast, confirmDialog, UiButton, UiSelect, type SelectOption } from '@/ui'
import {
  addDrawingLink,
  listDrawings,
  removeDrawingLink,
  listRequirementDrawings,
  listWorkItemDrawings,
  listWikiPageDrawings,
  type DrawingListItem,
  type DrawingTargetType,
  type LinkedDrawing,
} from '@/api/drawings'

const props = defineProps<{
  projectId: number
  targetType: DrawingTargetType
  targetId: number
}>()

const router = useRouter()
const linked = ref<LinkedDrawing[]>([])
const candidates = ref<DrawingListItem[]>([])
const selectedToAdd = ref<string | null>(null)

async function loadLinked() {
  if (!props.targetId) {
    linked.value = []
    return
  }
  switch (props.targetType) {
    case 'requirement':
      linked.value = await listRequirementDrawings(props.targetId)
      break
    case 'work_item':
      linked.value = await listWorkItemDrawings(props.targetId)
      break
    case 'wiki_page':
      linked.value = await listWikiPageDrawings(props.targetId)
      break
  }
}

async function loadCandidates() {
  if (!props.projectId) return
  candidates.value = await listDrawings(props.projectId)
}

onMounted(async () => {
  await Promise.all([loadLinked(), loadCandidates()])
})

watch(
  () => [props.targetType, props.targetId, props.projectId],
  async () => {
    await Promise.all([loadLinked(), loadCandidates()])
  },
)

const linkedIds = computed(() => new Set(linked.value.map((l) => l.drawing_id)))

const availableOptions = computed<SelectOption[]>(() =>
  candidates.value
    .filter((c) => !linkedIds.value.has(c.id))
    .map((c) => ({ value: String(c.id), label: `${c.key} ${c.title}` })),
)

async function onAdd() {
  if (!selectedToAdd.value) return
  await addDrawingLink(Number(selectedToAdd.value), props.targetType, props.targetId)
  toast.success('已关联')
  selectedToAdd.value = null
  loadLinked()
}

async function onRemove(d: LinkedDrawing) {
  if (
    !(await confirmDialog({
      title: '解除关联',
      message: `解除与 ${d.key} ${d.title} 的关联?`,
    }))
  )
    return
  await removeDrawingLink(d.drawing_id, props.targetType, props.targetId)
  toast.success('已解除')
  loadLinked()
}

function gotoDetail(d: LinkedDrawing) {
  router.push({
    name: 'project-drawing-detail',
    params: { id: props.projectId, drwId: d.drawing_id },
  })
}
</script>

<template>
  <section class="border-t border-[var(--color-border)] pt-4 mt-4">
    <h4 class="text-sm font-medium mb-3 flex items-center gap-2">
      <ImageIcon :size="14" /> 关联画板 ({{ linked.length }})
    </h4>

    <div v-if="linked.length" class="grid grid-cols-2 sm:grid-cols-3 gap-3 mb-3">
      <div
        v-for="d in linked"
        :key="d.drawing_id"
        class="bg-[var(--color-surface-soft)] rounded border border-[var(--color-border)] overflow-hidden cursor-pointer hover:border-[var(--color-primary)] relative"
        @click="gotoDetail(d)"
      >
        <div class="aspect-video bg-[var(--color-bg)] flex items-center justify-center">
          <img
            v-if="d.thumbnail_url"
            :src="d.thumbnail_url"
            class="w-full h-full object-contain"
          />
          <ImageIcon v-else :size="24" class="text-[var(--color-text-faint)]" />
        </div>
        <div class="p-2 text-xs">
          <div class="font-mono text-[var(--color-text-muted)] truncate">{{ d.key }}</div>
          <div class="truncate">{{ d.title }}</div>
        </div>
        <button
          class="absolute top-1 right-1 p-1 rounded bg-[var(--color-bg)] hover:bg-[var(--color-danger)] hover:text-white"
          :title="`解除 ${d.key} 的关联`"
          @click.stop="onRemove(d)"
        >
          <X :size="12" />
        </button>
      </div>
    </div>

    <div class="flex gap-2 items-center">
      <UiSelect
        v-model="selectedToAdd"
        :options="availableOptions"
        placeholder="选择要关联的画板..."
        class="flex-1"
      />
      <UiButton variant="primary" :disabled="!selectedToAdd" @click="onAdd">
        <Plus :size="12" /> 关联
      </UiButton>
    </div>
  </section>
</template>
