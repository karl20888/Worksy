import client from './client'

export type EmailStatus = 'pending' | 'sent' | 'failed' | 'dead'

export interface OutboundEmail {
  id: number
  to_address: string
  subject: string
  status: EmailStatus
  attempts: number
  next_retry_at: string
  last_error: string | null
  payload: unknown
  created_at: string
  updated_at: string
}

export interface OutboundEmailSummary {
  pending: number
  sent: number
  failed: number
  dead: number
  smtp_enabled: boolean
  smtp_host: string | null
  smtp_from: string
}

export async function listOutboundEmails(params: {
  status?: EmailStatus
  limit?: number
} = {}) {
  const { data } = await client.get<OutboundEmail[]>('/admin/outbound-emails', { params })
  return data
}

export async function fetchEmailSummary() {
  const { data } = await client.get<OutboundEmailSummary>('/admin/outbound-emails/summary')
  return data
}

export const EMAIL_STATUS_META: Record<EmailStatus, { label: string; color: string; bg: string }> = {
  pending: { label: '待发',   color: '#f59e0b', bg: '#fef3c7' },
  sent:    { label: '已发送', color: '#10b981', bg: '#d1fae5' },
  failed:  { label: '失败',   color: '#ef4444', bg: '#fee2e2' },
  dead:    { label: '放弃',   color: '#6b7280', bg: '#f3f4f6' },
}
