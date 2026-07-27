<script setup lang="ts">
import { computed, ref } from 'vue'
import { MessageSquare } from 'lucide-vue-next'
import client from '@/api/client'
import ConversationList from './ConversationList.vue'
import ChatView from './ChatView.vue'
import type { ConversationView, MessageView } from '@/api/aiChat'
import { listConversations, createConversation, getConversation, deleteConversation, updateConversation } from '@/api/aiChat'
import { listProjects, type Project } from '@/api/projects'
import { toast } from '@/ui'

const conversations = ref<ConversationView[]>([])
const activeId = ref<number | null>(null)
const messages = ref<MessageView[]>([])
const streaming = ref(false)
const loading = ref(false)
const aiAvatarUrl = ref<string | null>(null)
const projects = ref<Project[]>([])

/** 当前会话绑定的项目：决定 ChatView 里能不能 @ 引用业务实体 */
const activeProjectId = computed<number | null>(
  () => conversations.value.find((c) => c.id === activeId.value)?.project_id ?? null,
)

async function loadProjects() {
  try {
    projects.value = await listProjects()
  } catch { /* 拿不到项目只是不能绑定，不该拦住聊天 */ }
}
loadProjects()

// 加载系统设置（AI 头像）
async function loadSettings() {
  try {
    const { data } = await client.get('/system-settings')
    aiAvatarUrl.value = (data as Record<string, unknown>)?.ai_avatar_url as string ?? null
  } catch { /* 非阻塞 */ }
}
loadSettings()

async function refreshConversations() {
  try {
    conversations.value = await listConversations()
  } catch {
    // 网络异常不阻塞页面
  }
}

async function selectConversation(id: number) {
  if (streaming.value) return
  loading.value = true
  try {
    const detail = await getConversation(id)
    // 先设消息再切 activeId —— ChatView 用 :key="activeId" 重建时需要已经拿到正确数据
    messages.value = detail.messages
    activeId.value = id
  } catch {
    toast.error('加载会话失败')
  } finally {
    loading.value = false
  }
}

async function handleCreate(agentType: string, projectId: number | null = null) {
  try {
    const conv = await createConversation(agentType, undefined, projectId)
    conversations.value.unshift(conv)
    activeId.value = conv.id
    messages.value = []
  } catch {
    toast.error('创建会话失败')
  }
}

async function handleDelete(id: number) {
  try {
    await deleteConversation(id)
  } catch {
    toast.error('删除失败')
    return
  }
  conversations.value = conversations.value.filter((c) => c.id !== id)
  if (activeId.value === id) {
    activeId.value = conversations.value[0]?.id ?? null
    if (activeId.value) {
      await selectConversation(activeId.value)
    } else {
      messages.value = []
    }
  }
}

async function handleRename(id: number, title: string) {
  try {
    await updateConversation(id, title)
    const c = conversations.value.find((c) => c.id === id)
    if (c) c.title = title
  } catch {
    toast.error('重命名失败')
  }
}

// ChatView 通知父组件更新消息列表
function updateMessages(newMessages: MessageView[]) {
  messages.value = newMessages
}

function handleStreaming(val: boolean) {
  streaming.value = val
}

// 初始加载
refreshConversations().then(() => {
  if (conversations.value.length === 0) {
    handleCreate('chat')
  } else {
    selectConversation(conversations.value[0].id)
  }
})
</script>

<template>
  <div class="flex h-full -m-6 overflow-hidden">
    <ConversationList
      :conversations="conversations"
      :active-id="activeId"
      :disabled="streaming"
      :projects="projects"
      @select="selectConversation"
      @create="handleCreate"
      @delete="handleDelete"
      @rename="handleRename"
    />
    <div class="flex-1 flex flex-col min-w-0">
      <template v-if="activeId">
        <ChatView
          :key="activeId"
          :conversation-id="activeId"
          :agent-type="conversations.find(c => c.id === activeId)?.agent_type ?? 'chat'"
          :ai-avatar-url="aiAvatarUrl"
          :project-id="activeProjectId"
          :messages="messages"
          :streaming="streaming"
          @update:messages="updateMessages"
          @streaming="handleStreaming"
        />
      </template>
      <template v-else>
        <div class="flex-1 flex items-center justify-center">
          <div class="text-center text-muted-foreground">
            <MessageSquare class="mx-auto mb-3 size-12 opacity-30" />
            <p class="text-lg">选择一个会话或创建新会话</p>
            <p class="text-sm mt-1">开始 AI 对话、生成图片或视频</p>
          </div>
        </div>
      </template>
    </div>
  </div>
</template>
