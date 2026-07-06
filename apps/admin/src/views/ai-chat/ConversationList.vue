<script setup lang="ts">
import { ref } from 'vue'
import { Plus, Trash2, MessageSquare, ImageIcon, Video, Pencil } from 'lucide-vue-next'
import type { ConversationView } from '@/api/aiChat'

defineProps<{
  conversations: ConversationView[]
  activeId: number | null
  disabled: boolean
}>()

const emit = defineEmits<{
  select: [id: number]
  create: [agentType: string]
  delete: [id: number]
  rename: [id: number, title: string]
}>()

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
    <!-- 新建按钮 -->
    <div class="p-3">
      <button
        class="flex items-center gap-2 w-full px-3 py-2 text-sm font-medium rounded-lg bg-primary text-primary-foreground hover:bg-primary/90 transition-colors cursor-pointer"
        @click="emit('create', 'chat')"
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
