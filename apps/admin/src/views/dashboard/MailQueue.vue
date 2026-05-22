<script setup lang="ts">
import { onMounted, ref, watch } from 'vue'
import { toast } from '@/ui'
import { Loader2, RefreshCw } from 'lucide-vue-next'
import { useAuthStore } from '@/stores/auth'
import {
  fetchEmailSummary,
  listOutboundEmails,
  EMAIL_STATUS_META,
  type EmailStatus,
  type OutboundEmail,
  type OutboundEmailSummary,
} from '@/api/admin'
import EmptyArt from '@/components/EmptyArt.vue'
import { UiButton } from '@/ui'

const auth = useAuthStore()
const summary = ref<OutboundEmailSummary | null>(null)
const emails = ref<OutboundEmail[]>([])
const loading = ref(false)
const statusFilter = ref<EmailStatus | null>(null)

async function refresh() {
  if (!auth.isSuperAdmin) return
  loading.value = true
  try {
    const [s, list] = await Promise.all([
      fetchEmailSummary(),
      listOutboundEmails({ status: statusFilter.value ?? undefined, limit: 100 }),
    ])
    summary.value = s
    emails.value = list
  } catch (e) {
    console.error(e)
    toast.error('加载邮件队列失败')
  } finally {
    loading.value = false
  }
}

onMounted(refresh)
watch(statusFilter, refresh)

function relativeTime(iso: string): string {
  const t = new Date(iso).getTime()
  const diff = Date.now() - t
  if (diff < 60_000) return `${Math.floor(diff / 1000)} 秒前`
  if (diff < 3600_000) return `${Math.floor(diff / 60_000)} 分钟前`
  if (diff < 86_400_000) return `${Math.floor(diff / 3600_000)} 小时前`
  return new Date(iso).toLocaleString()
}

const FILTERS: { key: EmailStatus | null; label: string }[] = [
  { key: null, label: '全部' },
  { key: 'pending', label: '待发' },
  { key: 'sent', label: '已发送' },
  { key: 'failed', label: '失败' },
  { key: 'dead', label: '放弃' },
]
</script>

<template>
  <div class="flex flex-col gap-3.5">
    <EmptyArt v-if="!auth.isSuperAdmin" type="box" title="此页面仅系统管理员可访问" />
    <template v-else>
      <div class="flex justify-between items-start">
        <div>
          <h3 class="m-0 text-lg font-bold text-[var(--color-text)]">📤 邮件队列</h3>
          <p class="m-0 mt-1 text-[13px] text-[var(--color-text-muted)]">
            所有由业务事件入队的邮件，worker 后台扫表发送
          </p>
        </div>
        <UiButton variant="ghost" @click="refresh">
          <RefreshCw :size="14" :class="loading && 'animate-spin'" />
          刷新
        </UiButton>
      </div>

      <!-- SMTP 状态卡 -->
      <div
        class="rounded-lg border border-[var(--color-border)] p-4"
        :class="summary?.smtp_enabled ? 'bg-[var(--color-surface)]' : 'bg-[var(--color-surface-soft)]'"
      >
        <div class="flex items-center gap-3.5">
          <div
            class="w-3.5 h-3.5 rounded-full shrink-0"
            :class="
              summary?.smtp_enabled
                ? 'bg-[var(--color-success)] shadow-[0_0_0_4px_var(--color-success-soft)] animate-pulse'
                : 'bg-[var(--color-text-faint)] shadow-[0_0_0_4px_var(--color-surface-soft)]'
            "
          />
          <div class="flex-1">
            <div class="font-semibold text-sm text-[var(--color-text)]">
              SMTP {{ summary?.smtp_enabled ? '已配置' : '未配置' }}
            </div>
            <div class="text-xs text-[var(--color-text-muted)] mt-0.5">
              <template v-if="summary?.smtp_enabled">
                Host: <b>{{ summary.smtp_host }}</b> · From: <b>{{ summary.smtp_from }}</b>
              </template>
              <template v-else>
                邮件会持续入队（状态 pending），但 worker 不会真发。
                在 backend/.env 设置 SMTP_HOST/SMTP_USER/SMTP_PASS 然后重启后端即可启用。
              </template>
            </div>
          </div>
        </div>
      </div>

      <!-- 4 张统计卡 -->
      <div class="grid grid-cols-4 gap-3">
        <button
          v-for="f in FILTERS.filter((x) => x.key)"
          :key="String(f.key)"
          type="button"
          class="relative overflow-hidden text-left px-4 py-3.5 rounded-lg border bg-[var(--color-surface)]
                 transition-all cursor-pointer hover:-translate-y-0.5 hover:shadow-[var(--shadow)]"
          :class="
            statusFilter === f.key
              ? 'border-[color:var(--accent)] shadow-[var(--shadow)]'
              : 'border-[var(--color-border)]'
          "
          :style="{ '--accent': EMAIL_STATUS_META[f.key as EmailStatus].color }"
          @click="statusFilter = statusFilter === f.key ? null : (f.key as EmailStatus)"
        >
          <span class="absolute left-0 top-0 bottom-0 w-[3px]" :style="{ background: EMAIL_STATUS_META[f.key as EmailStatus].color }" />
          <div class="text-xs text-[var(--color-text-muted)] mb-1">{{ f.label }}</div>
          <div class="text-[26px] font-extrabold text-[var(--color-text)]">
            {{ summary ? summary[f.key as EmailStatus] : 0 }}
          </div>
        </button>
      </div>

      <!-- 过滤芯片 -->
      <div class="flex gap-1.5 flex-wrap">
        <button
          v-for="f in FILTERS"
          :key="String(f.key)"
          type="button"
          class="px-3 py-1 rounded-full text-xs border bg-[var(--color-surface)] cursor-pointer transition-colors"
          :class="
            statusFilter === f.key
              ? 'bg-[var(--color-primary-soft)] text-[var(--color-primary)] border-[var(--color-primary)] font-semibold'
              : 'text-[var(--color-text-muted)] border-[var(--color-border)] hover:text-[var(--color-primary)] hover:border-[var(--color-primary)]'
          "
          @click="statusFilter = f.key"
        >
          {{ f.label }}
        </button>
      </div>

      <EmptyArt
        v-if="!loading && emails.length === 0"
        type="inbox"
        title="队列里没有邮件"
        :hint="statusFilter ? `当前过滤：${statusFilter}` : '所有事件触发的邮件都会出现在这里'"
      />

      <div
        v-else
        class="rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] overflow-hidden"
      >
        <div class="max-h-[520px] overflow-auto">
          <table class="w-full text-sm border-collapse">
            <thead class="bg-[var(--color-surface-soft)] sticky top-0">
              <tr class="text-left text-[12px] font-semibold text-[var(--color-text-muted)]">
                <th class="px-3 py-2.5 w-[70px]">ID</th>
                <th class="px-3 py-2.5 w-[90px]">状态</th>
                <th class="px-3 py-2.5 w-[200px]">收件人</th>
                <th class="px-3 py-2.5">标题</th>
                <th class="px-3 py-2.5 w-[80px]">重试</th>
                <th class="px-3 py-2.5 w-[130px]">下次重试</th>
                <th class="px-3 py-2.5">错误</th>
                <th class="px-3 py-2.5 w-[130px]">创建于</th>
              </tr>
            </thead>
            <tbody>
              <tr
                v-if="loading"
              >
                <td colspan="8" class="px-3 py-8 text-center text-[var(--color-text-muted)]">
                  <Loader2 :size="14" class="inline animate-spin mr-1" />加载中…
                </td>
              </tr>
              <tr
                v-for="row in emails"
                :key="row.id"
                class="border-t border-[var(--color-border)] hover:bg-[var(--color-surface-soft)]"
              >
                <td class="px-3 py-2.5 font-mono text-[var(--color-text-muted)]">{{ row.id }}</td>
                <td class="px-3 py-2.5">
                  <span
                    class="inline-block px-2 py-0.5 rounded-full text-[11px] font-semibold"
                    :style="{
                      background: EMAIL_STATUS_META[row.status as EmailStatus].bg,
                      color: EMAIL_STATUS_META[row.status as EmailStatus].color,
                    }"
                  >
                    {{ EMAIL_STATUS_META[row.status as EmailStatus].label }}
                  </span>
                </td>
                <td class="px-3 py-2.5 text-[var(--color-text)]">{{ row.to_address }}</td>
                <td class="px-3 py-2.5 text-[var(--color-text)]">{{ row.subject }}</td>
                <td class="px-3 py-2.5" :class="row.attempts > 0 && 'text-[var(--color-warning)] font-semibold'">
                  {{ row.attempts }}
                </td>
                <td class="px-3 py-2.5 text-[var(--color-text-faint)]" :title="row.next_retry_at">
                  {{ relativeTime(row.next_retry_at) }}
                </td>
                <td class="px-3 py-2.5">
                  <span
                    v-if="row.last_error"
                    class="text-[var(--color-danger)] text-xs inline-block max-w-[240px] truncate"
                    :title="row.last_error"
                  >
                    {{ row.last_error }}
                  </span>
                  <span v-else class="text-[var(--color-text-faint)]">—</span>
                </td>
                <td class="px-3 py-2.5 text-[var(--color-text-faint)]">{{ relativeTime(row.created_at) }}</td>
              </tr>
            </tbody>
          </table>
        </div>
      </div>
    </template>
  </div>
</template>
