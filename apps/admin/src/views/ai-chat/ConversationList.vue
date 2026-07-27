<script setup lang="ts">
import { computed, ref } from 'vue'
import { Plus, Trash2, MessageSquare, ImageIcon, Video, Pencil, FolderGit2 } from 'lucide-vue-next'
import { UiSelect, type SelectOption } from '@/ui'
import type { ConversationView } from '@/api/aiChat'
import type { Project } from '@/api/projects'

const props = defineProps<{
  conversations: ConversationView[]
  activeId: number | null
  disabled: boolean
  projects: Project[]
}>()

const emit = defineEmits<{
  select: [id: number]
  create: [agentType: string, projectId: number | null]
  delete: [id: number]
  rename: [id: number, title: string]
}>()

// 只在"新建"这一刻生效：会话建好后项目就定死了，这里不做事后改绑
const newConvProjectId = ref<number | null>(null)
const projectOptions = computed<SelectOption[]>(() =>
  props.projects.map((p) => ({ label: `${p.key} · ${p.name}`, value: p.id })),
)
const projectNameOf = computed<Record<number, string>>(() =>
  Object.fromEntries(props.projects.map((p) => [p.id, p.name])),
)

const editingId = ref<number | null>(null)
const editTitle = ref('')

const AGENT_META: Record<string, { icon: typeof MessageSquare; label: string; color: string }> = {
  chat: { icon: MessageSquare, label: '聊天', color: 'text-blue-500' },
  image: { icon: ImageIcon, label: '图片', color: 'text-purple-500' },
  video: { icon: Video, label: '视频', color: 'text-orange-500' },
}

function startRename(conv: ConversationView) {
  editingId.value = conv.id
  editTitle.value = conv.title
}

function confirmRename() {
  if (!editingId.value) return
  const t = editTitle.value.trim()
  if (!t || t.length > 80) return
  emit('rename', editingId.value, t)
  editingId.value = null
}

function cancelRename() {
  editingId.value = null
}
</script>

<template>
  <div class="w-[260px] border-r border-border bg-background flex flex-col shrink-0">
    <!-- 新建按钮 + 项目绑定 -->
    <div class="p-3 flex flex-col gap-2">
      <UiSelect
        v-model="newConvProjectId"
        :options="projectOptions"
        size="sm"
        clearable
        placeholder="不绑定项目（通用）"
      />
      <button
        class="flex items-center gap-2 w-full px-3 py-2 text-sm font-medium rounded-lg bg-primary text-primary-foreground hover:bg-primary/90 transition-colors cursor-pointer"
        @click="emit('create', 'chat', newConvProjectId)"
      >
        <Plus class="size-4" />
        新建对话
      </button>
    </div>

    <!-- 会话列表 -->
    <div class="flex-1 overflow-y-auto">
      <div v-if="conversations.length === 0" class="px-4 py-8 text-center text-sm text-muted-foreground">
        暂无会话
      </div>
      <div
        v-for="conv in conversations"
        :key="conv.id"
        class="group relative px-3 py-2.5 cursor-pointer border-l-[3px] transition-colors"
        :class="[
          activeId === conv.id
            ? 'border-l-primary bg-primary/5'
            : 'border-l-transparent hover:bg-accent',
          disabled ? 'pointer-events-none opacity-60' : '',
        ]"
        @click="emit('select', conv.id)"
      >
        <!-- 图标 -->
        <component
          :is="AGENT_META[conv.agent_type]?.icon ?? MessageSquare"
          class="size-4 inline-block mr-2"
          :class="AGENT_META[conv.agent_type]?.color ?? 'text-muted-foreground'"
        />
        <!-- 标题 -->
        <template v-if="editingId === conv.id">
          <input
            v-model="editTitle"
            class="w-full text-sm bg-background border border-border rounded px-1 py-0.5"
            maxlength="80"
            @blur="confirmRename"
            @keydown.enter="confirmRename"
            @keydown.escape="cancelRename"
            @click.stop
          />
        </template>
        <template v-else>
          <span class="text-sm truncate max-w-[160px] inline-block align-middle" :title="conv.title">
            {{ conv.title }}
          </span>
        </template>
        <!-- 绑定项目：一眼看出这个会话挂在哪，未知 id（跨组织/已删）就不显示 -->
        <div v-if="conv.project_id && projectNameOf[conv.project_id]" class="mt-0.5 ml-6">
          <span
            class="inline-flex items-center gap-1 max-w-[150px] px-1.5 py-px rounded text-[11px]
                   bg-[var(--color-primary-soft)] text-[var(--color-primary)]"
            :title="projectNameOf[conv.project_id]"
          >
            <FolderGit2 class="size-3 shrink-0" />
            <span class="truncate">{{ projectNameOf[conv.project_id] }}</span>
          </span>
        </div>

        <!-- 操作按钮 -->
        <span class="absolute right-2 top-1/2 -translate-y-1/2 hidden group-hover:flex items-center gap-1">
          <button
            class="p-1 rounded hover:bg-accent-foreground/10 text-muted-foreground cursor-pointer"
            title="重命名"
            @click.stop="startRename(conv)"
          >
            <Pencil class="size-3" />
          </button>
          <button
            class="p-1 rounded hover:bg-red-100 text-muted-foreground hover:text-red-500 cursor-pointer"
            title="删除"
            @click.stop="emit('delete', conv.id)"
          >
            <Trash2 class="size-3" />
          </button>
        </span>
      </div>
    </div>

  </div>
</template>
