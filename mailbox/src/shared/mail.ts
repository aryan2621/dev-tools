export type Account = { id: number; email: string; name: string | null }

export type MessageRow = {
  id: number
  account_id: number
  account_email: string
  folder: string
  uid: number
  thread_id: string
  message_id: string | null
  refs: string | null
  subject: string
  from_addr: string
  to_addr: string
  date: number
  snippet: string
  seen: number
  snoozed_until: number | null
  text?: string
  html?: string | null
  cnt?: number
}

export type Draft = {
  accountId: number
  to: string
  cc?: string
  subject: string
  text: string
  inReplyTo?: string
  references?: string
}

export type Settings = { undoSeconds: string; ollamaModel: string }
export type AiKind = 'summary' | 'reply'

export function replySubject(subject: string): string {
  return /^re:/i.test(subject.trim()) ? subject : `Re: ${subject}`
}

export function replyHeaders(msg: Pick<MessageRow, 'message_id' | 'refs'>): {
  inReplyTo?: string
  references?: string
} {
  if (!msg.message_id) return {}
  return {
    inReplyTo: msg.message_id,
    references: [msg.refs, msg.message_id].filter(Boolean).join(' ')
  }
}
