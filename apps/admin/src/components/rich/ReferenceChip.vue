<script setup lang="ts">
import { computed } from 'vue'
import { useRouter } from 'vue-router'
import { useProjectStore } from '@/stores/project'
import { chipVisual } from './refVisual'
import { refToPath, type RefType } from '@/api/references'

const props = withDefaults(
  defineProps<{
    type: string
    id: number | string
    label: string
    itemType?: string | null
    exists?: boolean
    /** 是否可点击跳转（编辑态下传 false，仅展示） */
    navigable?: boolean
    /** resolve 返回的权威跳转 path（优先于 refToPath，支持跨项目目标） */
    urlHint?: string | null
    /** repo_file 用 */
    refStr?: string
    path?: string
  }>(),
  { exists: true, navigable: true, itemType: null, urlHint: null },
)

const router = useRouter()
const project = useProjectStore()
const v = computed(() => chipVisual(props.type, props.itemType))
const clickable = computed(() => props.navigable && props.exists)

function go() {
  if (!clickable.value) return
  if (props.urlHint) {
    router.push(props.urlHint)
    return
  }
  const pid = project.current?.id ?? 0
  const path = refToPath(
    {
      type: props.type as RefType,
      id: Number(props.id),
      ref: props.refStr,
      path: props.path,
    },
    pid,
  )
  if (path) router.push(path)
}
</script>

<template>
  <component
    :is="clickable ? 'button' : 'span'"
    :type="clickable ? 'button' : undefined"
    class="worksy-ref-chip inline-flex items-center gap-1 px-1.5 py-px rounded-[5px] text-[0.92em] font-medium align-baseline transition-all"
    :class="
      exists
        ? clickable
          ? 'cursor-pointer hover:brightness-95'
          : ''
        : 'opacity-55 line-through cursor-not-allowed'
    "
    :style="{ color: v.color, background: v.bg }"
    :title="exists ? label : '引用已失效（目标可能已删除）'"
    @click.stop.prevent="go"
  >
    <component :is="v.icon" :size="12" class="shrink-0" />
    <span class="truncate max-w-[200px]">{{ label }}</span>
  </component>
</template>
