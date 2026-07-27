<script setup lang="ts">
import { computed } from 'vue'
import { useAuthStore } from '@/stores/auth'
import type { MessageView } from '@/api/aiChat'
import MarkdownContent from './MarkdownContent.vue'
import RefChips from './RefChips.vue'
import { fallbackChip, type ChatRefChip } from './refChip'

const props = withDefaults(
  defineProps<{
    message: MessageView
    aiAvatarUrl: string | null
    /** token → 标签的解析结果，由 ChatView 统一批量解析后下发 */
    refLabels?: Record<string, ChatRefChip>
  }>(),
  { refLabels: () => ({}) },
)

const auth = useAuthStore()

const isUser = props.message.role === 'user'
const isAssistant = props.message.role === 'assistant'

const userAvatar = computed(() => auth.user?.avatar_url ?? null)

const hasImage = computed(() => !!props.message.metadata?.image_url)
const hasVideo = computed(() => !!props.message.metadata?.video_id)
const videoStatus = computed(() => props.message.metadata?.status ?? '')
const videoUrl = computed(() => props.message.metadata?.video_url ?? '')

/** 这条消息当时喂给 AI 的业务引用（只读回看） */
const refChips = computed<ChatRefChip[]>(() =>
  (props.message.metadata?.refs ?? [])
    .map((t) => props.refLabels[t] ?? fallbackChip(t))
    .filter((c): c is ChatRefChip => c !== null),
)

function openImage() {
  const url = props.message.metadata?.image_url
  if (url) window.open(url, '_blank')
}
</script>

<template>
  <div class="flex gap-3" :class="isUser ? 'justify-end' : 'justify-start'">
    <!-- AI 头像 -->
    <div v-if="isAssistant" class="size-8 rounded-full shrink-0 overflow-hidden flex items-center justify-center bg-primary/10">
      <img v-if="aiAvatarUrl" :src="aiAvatarUrl" class="size-full object-cover" alt="AI" />
      <span v-else class="text-xs font-extrabold text-primary">W</span>
    </div>

    <!-- 气泡 -->
    <div
      class="max-w-[75%] rounded-2xl px-4 py-2.5 text-sm leading-relaxed"
      :class="isUser ? 'bg-primary text-primary-foreground rounded-br-md' : 'bg-accent text-accent-foreground rounded-bl-md'"
    >
      <!-- 文本：AI Markdown / 用户纯文本 -->
      <MarkdownContent v-if="isAssistant && message.content" :content="message.content" />
      <div v-else-if="isUser && message.content" class="whitespace-pre-wrap break-words">{{ message.content }}</div>

      <!-- 引用回看：气泡底部列出当时喂给 AI 的实体 -->
      <div v-if="isUser && refChips.length > 0" class="mt-2">
        <RefChips :chips="refChips" />
      </div>

      <!-- 图片 -->
      <div v-if="hasImage" class="mt-2">
        <img :src="message.metadata!.image_url" alt="Generated" class="max-w-full rounded-lg cursor-pointer hover:opacity-90 transition-opacity" loading="lazy" @click="openImage" />
      </div>

      <!-- 视频 -->
      <div v-if="hasVideo" class="mt-2">
        <div v-if="videoStatus === 'queued' || videoStatus === 'in_progress'" class="flex items-center gap-2 text-xs text-muted-foreground">
          <span class="inline-block size-3 border-2 border-current border-t-transparent rounded-full animate-spin" />视频生成中...
        </div>
        <video v-else-if="videoStatus === 'completed' && videoUrl" :src="videoUrl" controls class="max-w-full rounded-lg" :style="{ maxHeight: '400px' }" />
        <div v-else-if="videoStatus === 'failed'" class="text-xs text-destructive">视频生成失败，请重试</div>
      </div>

      <!-- 流式闪烁光标：只认显式的 streaming 态；靠"content 为空"推断会让出错的空气泡永远闪 -->
      <span v-if="isAssistant && message.status === 'streaming' && !hasImage && !hasVideo" class="inline-block w-2 h-4 bg-current ml-0.5 animate-pulse align-middle" />
    </div>

    <!-- 用户头像 -->
    <div v-if="isUser" class="size-8 rounded-full shrink-0 overflow-hidden flex items-center justify-center bg-secondary">
      <img v-if="userAvatar" :src="userAvatar" class="size-full object-cover" alt="User" />
      <span v-else class="text-xs font-bold text-secondary-foreground">{{ auth.user?.display_name?.[0] ?? 'U' }}</span>
    </div>
  </div>
</template>
