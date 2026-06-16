<script setup lang="ts">
import { nextTick, onMounted, ref, watch } from 'vue'
import { toast, confirmDialog } from '@/ui'
import { MessageCircle, Pencil, Trash2 } from 'lucide-vue-next'
import {
  PopoverRoot,
  PopoverAnchor,
  PopoverPortal,
  PopoverContent,
} from 'reka-ui'
import { useAuthStore } from '@/stores/auth'
import { useProjectStore } from '@/stores/project'
import {
  createComment,
  deleteComment,
  listComments,
  updateComment,
  type Comment,
  type CommentTargetType,
} from '@/api/comments'
import { UiAvatar, UiButton, UiTextarea } from '@/ui'
import { useMentionSuggest } from '@/composables/useMentionSuggest'
import ReferencePicker from '@/components/rich/ReferencePicker.vue'
import CommentBody from '@/components/CommentBody.vue'
import type { MentionItem } from '@/api/references'

const props = defineProps<{
  targetType: CommentTargetType
  targetId: number | null
}>()

const auth = useAuthStore()
const project = useProjectStore()

const comments = ref<Comment[]>([])
const loading = ref(false)
const submitting = ref(false)
const input = ref('')
const inputEl = ref<HTMLTextAreaElement | null>(null)

const editingId = ref<number | null>(null)
const editingContent = ref('')

// 统一 @ 引用：搜人 + 内容
const suggest = useMentionSuggest()
const showMention = ref(false)
const mentionAnchor = ref<{ start: number; end: number; el: HTMLTextAreaElement } | null>(null)

async function refresh() {
  if (!props.targetId) {
    comments.value = []
    return
  }
  loading.value = true
  try {
    comments.value = await listComments(props.targetType, props.targetId)
  } finally {
    loading.value = false
  }
}

onMounted(refresh)
watch(() => props.targetId, refresh)

function relativeTime(iso: string): string {
  const t = new Date(iso).getTime()
  const diff = Date.now() - t
  if (diff < 60_000) return '刚刚'
  if (diff < 3600_000) return `${Math.floor(diff / 60_000)} 分钟前`
  if (diff < 86_400_000) return `${Math.floor(diff / 3600_000)} 小时前`
  if (diff < 7 * 86_400_000) return `${Math.floor(diff / 86_400_000)} 天前`
  return new Date(iso).toLocaleString()
}

function canEdit(c: Comment) {
  return c.author_id === auth.user?.id
}
function canDelete(c: Comment) {
  if (canEdit(c)) return true
  if (auth.isSuperAdmin) return true
  return project.canManage
}

async function onSubmit() {
  if (!props.targetId) return
  const content = input.value.trim()
  if (!content) return
  submitting.value = true
  try {
    const c = await createComment(props.targetType, props.targetId, content)
    comments.value.push(c)
    input.value = ''
    closeMentionDropdown()
    toast.success('已发布')
  } finally {
    submitting.value = false
  }
}

function startEdit(c: Comment) {
  editingId.value = c.id
  editingContent.value = c.content
}
async function saveEdit(c: Comment) {
  const content = editingContent.value.trim()
  if (!content) return
  const updated = await updateComment(c.id, content)
  const idx = comments.value.findIndex((x) => x.id === c.id)
  if (idx >= 0) comments.value[idx] = updated
  editingId.value = null
  editingContent.value = ''
  toast.success('已保存')
}
function cancelEdit() {
  editingId.value = null
  editingContent.value = ''
}
async function onDelete(c: Comment) {
  if (!(await confirmDialog({ message: '确认删除这条评论？', type: 'danger' }))) return
  await deleteComment(c.id)
  comments.value = comments.value.filter((x) => x.id !== c.id)
  toast.success('已删除')
}

function checkMentionTrigger(textarea: HTMLTextAreaElement) {
  const value = textarea.value
  const cursor = textarea.selectionStart ?? value.length
  let i = cursor - 1
  while (i >= 0) {
    const c = value[i]
    if (c === '@') {
      const prev = i === 0 ? '' : value[i - 1]
      const before_ok = prev === '' || !/[A-Za-z0-9_]/.test(prev)
      if (!before_ok) {
        closeMentionDropdown()
        return
      }
      const tail = value.slice(i + 1, cursor)
      // 允许 @ 后接「类型前缀:关键词」（如 @doc:登录）；普通字符也放行
      if (!/^[A-Za-z0-9_一-龥:.\-/]*$/.test(tail)) {
        closeMentionDropdown()
        return
      }
      mentionAnchor.value = { start: i, end: cursor, el: textarea }
      showMention.value = true
      if (project.current) suggest.run(project.current.id, tail)
      return
    }
    if (/\s/.test(c)) break
    i--
  }
  closeMentionDropdown()
}

function closeMentionDropdown() {
  showMention.value = false
  mentionAnchor.value = null
  suggest.reset()
}

function onInputBlur() {
  setTimeout(closeMentionDropdown, 150)
}

/** 选中候选：user → @username；内容 → [label](token) */
function onPick(item: MentionItem) {
  const anchor = mentionAnchor.value
  if (!anchor) return
  const el = anchor.el
  const before = el.value.slice(0, anchor.start)
  const after = el.value.slice(anchor.end)
  const token =
    item.kind === 'user' ? `@${item.username} ` : `[${item.label}](${item.token}) `
  const newValue = `${before}${token}${after}`
  el.value = newValue
  if (el === inputEl.value) {
    input.value = newValue
  }
  const newCursor = (before + token).length
  nextTick(() => {
    el.focus()
    el.setSelectionRange(newCursor, newCursor)
  })
  closeMentionDropdown()
}

function onInputEvent(e: Event) {
  const t = e.target as HTMLTextAreaElement
  nextTick(() => checkMentionTrigger(t))
}

function onKeydownInput(e: KeyboardEvent) {
  if (!showMention.value) {
    if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
      e.preventDefault()
      onSubmit()
    }
    return
  }
  if (e.key === 'ArrowDown') {
    e.preventDefault()
    suggest.move(1)
  } else if (e.key === 'ArrowUp') {
    e.preventDefault()
    suggest.move(-1)
  } else if (e.key === 'Enter' || e.key === 'Tab') {
    if (suggest.active.value) {
      e.preventDefault()
      onPick(suggest.active.value)
    }
  } else if (e.key === 'Escape') {
    e.preventDefault()
    closeMentionDropdown()
  }
}
</script>

<template>
  <div class="flex flex-col gap-3 mt-3">
    <div class="flex items-center gap-1.5 font-semibold pb-2 border-b border-[var(--color-border)]">
      <MessageCircle :size="14" class="text-[var(--color-primary)]" />
      <span class="mr-0.5 text-[var(--color-text)]">讨论</span>
      <span class="text-xs px-2 py-px rounded-full bg-[var(--color-surface-soft)] text-[var(--color-text-faint)]">
        {{ comments.length }}
      </span>
    </div>

    <div class="flex flex-col gap-3.5 max-h-[340px] overflow-y-auto">
      <div
        v-if="!loading && comments.length === 0"
        class="text-center py-6 text-sm text-[var(--color-text-faint)]"
      >
        💬 还没有评论，做第一个发声的人吧
      </div>
      <div v-for="c in comments" :key="c.id" class="flex gap-2.5 group">
        <UiAvatar :name="c.author_name" :src="c.author_avatar" :size="32" />
        <div class="flex-1 min-w-0">
          <div class="flex items-center gap-1.5 text-xs mb-1">
            <span class="font-semibold text-[13px] text-[var(--color-text)]">{{ c.author_name }}</span>
            <span class="text-[var(--color-text-faint)]">@{{ c.author_username }}</span>
            <span class="text-[var(--color-text-faint)]">·</span>
            <span class="text-[var(--color-text-faint)]">{{ relativeTime(c.created_at) }}</span>
            <span v-if="c.updated_at !== c.created_at" class="text-[var(--color-text-faint)]">（已编辑）</span>
            <span class="flex-1" />
            <button
              v-if="canEdit(c)"
              type="button"
              class="w-[22px] h-[22px] inline-flex items-center justify-center rounded cursor-pointer opacity-0 group-hover:opacity-100 text-[var(--color-text-faint)] hover:bg-[var(--color-primary-soft)] hover:text-[var(--color-primary)] transition-all"
              title="编辑"
              @click="startEdit(c)"
            >
              <Pencil :size="12" />
            </button>
            <button
              v-if="canDelete(c)"
              type="button"
              class="w-[22px] h-[22px] inline-flex items-center justify-center rounded cursor-pointer opacity-0 group-hover:opacity-100 text-[var(--color-text-faint)] hover:bg-[var(--color-danger-soft)] hover:text-[var(--color-danger)] transition-all"
              title="删除"
              @click="onDelete(c)"
            >
              <Trash2 :size="12" />
            </button>
          </div>

          <div v-if="editingId === c.id" class="flex flex-col gap-1.5">
            <UiTextarea v-model="editingContent" :rows="3" autosize placeholder="使用 @用户名 提及他人 · @ 也可引用需求/文档" />
            <div class="flex justify-end gap-1.5">
              <UiButton variant="secondary" size="sm" @click="cancelEdit">取消</UiButton>
              <UiButton variant="primary" size="sm" @click="saveEdit(c)">保存</UiButton>
            </div>
          </div>
          <CommentBody v-else :content="c.content" />
        </div>
      </div>
    </div>

    <div class="flex gap-2.5 pt-2 border-t border-[var(--color-border)]">
      <UiAvatar :name="auth.user?.display_name ?? '我'" :src="auth.user?.avatar_url" :size="32" />
      <div class="flex-1">
        <PopoverRoot :open="showMention" @update:open="(v) => !v && closeMentionDropdown()">
          <PopoverAnchor as-child>
            <textarea
              ref="inputEl"
              v-model="input"
              class="w-full px-3 py-2.5 min-h-[72px] resize-y rounded-md outline-none transition-all
                     border border-[var(--color-border)] bg-[var(--color-surface-soft)] text-sm text-[var(--color-text)]
                     placeholder:text-[var(--color-text-faint)]
                     focus:border-[var(--color-primary)] focus:ring-2 focus:ring-[var(--color-primary)]/20"
              placeholder="发表评论… @ 提及成员或引用需求/文档/画板，⌘+Enter 快速发布"
              rows="3"
              @input="onInputEvent"
              @click="(e) => checkMentionTrigger(e.target as HTMLTextAreaElement)"
              @keydown="onKeydownInput"
              @blur="onInputBlur"
            />
          </PopoverAnchor>
          <PopoverPortal>
            <PopoverContent
              side="bottom"
              align="start"
              :side-offset="4"
              class="z-[100]"
              @open-auto-focus.prevent
              @close-auto-focus.prevent
              @interact-outside.prevent
            >
              <ReferencePicker
                :groups="suggest.groups.value"
                :active-uid="suggest.activeUid.value"
                :loading="suggest.loading.value"
                @pick="onPick"
                @hover="suggest.hover"
              />
            </PopoverContent>
          </PopoverPortal>
        </PopoverRoot>
        <div class="flex items-center justify-between mt-1.5 text-xs">
          <span class="text-[var(--color-text-faint)]">
            支持 <span class="kbd">@</span> 提及/引用 · <span class="kbd">⌘↵</span> 发布
          </span>
          <UiButton
            variant="primary"
            size="sm"
            :loading="submitting"
            :disabled="!input.trim()"
            @click="onSubmit"
          >
            发布
          </UiButton>
        </div>
      </div>
    </div>
  </div>
</template>
